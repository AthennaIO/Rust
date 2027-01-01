//! The names that a query takes as text: a column, a table, and an alias after `as`. Only
//! names pass, so a name never carries SQL: an expression goes in a `_raw` method.

use crate::DatabaseError;

/// A name quoted for PostgreSQL, part by part: `users.email` is `"users"."email"`, and a
/// `*` at the end stays.
pub(crate) fn column(name: &str) -> Result<String, DatabaseError> {
    let parts: Vec<&str> = name.trim().split('.').collect();

    if parts.len() > 3 {
        return Err(not_a_name(name));
    }

    let last = parts.len() - 1;
    let mut quoted = Vec::with_capacity(parts.len());

    for (index, part) in parts.iter().enumerate() {
        match *part {
            "*" if index == last => quoted.push("*".to_string()),
            part if is_identifier(part) => quoted.push(format!("\"{part}\"")),
            _ => return Err(not_a_name(name)),
        }
    }

    Ok(quoted.join("."))
}

/// A name that may end with an alias, as `users.email as contact` or `orders o`.
pub(crate) fn aliased(name: &str) -> Result<String, DatabaseError> {
    let words: Vec<&str> = name.split_whitespace().collect();

    let (name, alias) = match words.as_slice() {
        [name] => return column(name),
        [name, alias] => (*name, *alias),
        [name, word, alias] if word.eq_ignore_ascii_case("as") => (*name, *alias),
        _ => return Err(not_a_name(name)),
    };

    if !is_identifier(alias) || alias.eq_ignore_ascii_case("as") {
        return Err(not_a_name(alias));
    }

    Ok(format!("{} AS \"{alias}\"", column(name)?))
}

/// How the rest of a query calls a table: its alias, or the last part of its name, quoted.
/// `public.users` is `"users"`, and `orders as o` is `"o"`.
pub(crate) fn reference(table: &str) -> Result<String, DatabaseError> {
    aliased(table)?;

    let words: Vec<&str> = table.split_whitespace().collect();
    let last = words.last().copied().unwrap_or_default();
    let name = last.rsplit('.').next().unwrap_or_default();

    if words.len() == 1 && name == "*" {
        return Err(not_a_name(table));
    }

    Ok(format!("\"{name}\""))
}

/// The alias of a column of `select()`, quoted: one name, without a table.
pub(crate) fn alias(alias: &str) -> Result<String, DatabaseError> {
    if !is_identifier(alias) {
        return Err(not_a_name(alias));
    }

    Ok(format!("\"{alias}\""))
}

/// A step of a JSON path, as `tags`, `0` and `*` of `meta->tags->0` and `meta->*->name`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum JsonKey {
    /// A key of an object, or an index of an array when it is digits: PostgreSQL reads
    /// `0` either way in `#>`.
    Key(String),
    /// Every item of an array, `*`.
    Every,
}

/// A column with a path in its JSON, as `meta->a->b`: the column quoted, and the keys.
pub(crate) struct JsonPath {
    pub(crate) column: String,
    pub(crate) keys: Vec<JsonKey>,
}

impl JsonPath {
    /// Whether a key is `*`.
    pub(crate) fn every(&self) -> bool {
        self.keys.contains(&JsonKey::Every)
    }

    /// The keys as a `text[]` of SQL, as `'{"stats","0"}'`, when each one is plain: ASCII
    /// letters, digits, `_` and `-`, which need no escape, as in Laravel for Rust. The same
    /// path is then the same SQL in `SELECT`, `GROUP BY` and `ORDER BY`, which a value would
    /// not be. Each key is quoted, since a bare `null` would be a `NULL` of the array.
    pub(crate) fn literal(&self) -> Option<String> {
        let mut keys = Vec::with_capacity(self.keys.len());

        for key in &self.keys {
            match key {
                JsonKey::Key(key) if plain(key) => keys.push(format!("\"{key}\"")),
                _ => return None,
            }
        }

        Some(format!("'{{{}}}'", keys.join(",")))
    }
}

/// A key that goes in the SQL as it is. [`json_path()`] refuses an empty one.
fn plain(key: &str) -> bool {
    key.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The JSON path of a name with `->`, as `meta->a->0`, or `None` for a plain name. The
/// column is a name as in [`column()`]; the keys are any text: a plain key goes in the SQL
/// (see [`JsonPath::literal()`]), and the keys of another path go as a value.
pub(crate) fn json_path(name: &str) -> Option<Result<JsonPath, DatabaseError>> {
    let (column, path) = name.split_once("->")?;

    Some((|| {
        if column.trim().ends_with('*') {
            return Err(not_a_name(name));
        }

        let column = self::column(column)?;
        let keys = path
            .split("->")
            .map(|key| match key.trim() {
                "" => Err(DatabaseError::InvalidSql {
                    reason: format!(
                        "`{}` has an empty key in its JSON path",
                        name.chars().take(60).collect::<String>()
                    ),
                }),
                "*" => Ok(JsonKey::Every),
                key => Ok(JsonKey::Key(key.to_string())),
            })
            .collect::<Result<_, _>>()?;

        Ok(JsonPath { column, keys })
    })())
}

/// A part of a name without quotes: a letter or `_` first, then letters, digits, `_` or
/// `$`; a character that is not ASCII counts as a letter.
fn is_identifier(part: &str) -> bool {
    let mut chars = part.chars();

    chars
        .next()
        .is_some_and(|first| first.is_alphabetic() || first == '_')
        && chars.all(|char| char.is_alphanumeric() || char == '_' || char == '$')
}

fn not_a_name(name: &str) -> DatabaseError {
    let shown: String = name.chars().take(60).collect();

    DatabaseError::InvalidSql {
        reason: format!(
            "`{shown}` is not a name of a column or a table; write an expression with a `_raw` method"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quoted(name: &str) -> String {
        column(name).unwrap_or_else(|error| format!("error: {error}"))
    }

    fn with_alias(name: &str) -> String {
        aliased(name).unwrap_or_else(|error| format!("error: {error}"))
    }

    #[test]
    fn a_name_is_quoted_part_by_part() {
        assert_eq!(quoted("email"), r#""email""#);
        assert_eq!(quoted("users.email"), r#""users"."email""#);
        assert_eq!(quoted("public.users.email"), r#""public"."users"."email""#);
        assert_eq!(quoted("users.*"), r#""users".*"#);
        assert_eq!(quoted("*"), "*");
        assert_eq!(quoted("créditos"), r#""créditos""#);
        assert_eq!(quoted("user_id$2"), r#""user_id$2""#);
    }

    #[test]
    fn anything_else_is_refused() {
        for name in [
            "",
            "email; DROP TABLE users",
            "count(*)",
            "\"email\"",
            "a b",
            "1st",
            "*.email",
            "a.b.c.d",
            "users.",
            "meta->city",
        ] {
            assert!(quoted(name).starts_with("error:"), "{name}");
        }
    }

    #[test]
    fn a_table_is_referenced_by_its_alias_or_its_last_part() {
        let reference =
            |table: &str| super::reference(table).unwrap_or_else(|error| format!("error: {error}"));

        assert_eq!(reference("users"), r#""users""#);
        assert_eq!(reference("public.users"), r#""users""#);
        assert_eq!(reference("orders as o"), r#""o""#);
        assert_eq!(reference("orders o"), r#""o""#);
        assert!(reference("users; --").starts_with("error:"));
        assert!(reference("*").starts_with("error:"));
    }

    #[test]
    fn an_alias_comes_after_as_or_a_space() {
        assert_eq!(
            with_alias("users.email as contact"),
            r#""users"."email" AS "contact""#
        );
        assert_eq!(with_alias("orders AS o"), r#""orders" AS "o""#);
        assert_eq!(with_alias("orders o"), r#""orders" AS "o""#);
        assert_eq!(with_alias("users"), r#""users""#);
        assert!(with_alias("orders as").starts_with("error:"));
        assert!(with_alias("orders as o x").starts_with("error:"));
        assert!(with_alias("orders to o").starts_with("error:"));
        assert!(with_alias("orders as \"o\"").starts_with("error:"));
    }
}
