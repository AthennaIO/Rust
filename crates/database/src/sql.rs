//! The placeholders of a text of SQL: `?` is a value and `??` a name, outside
//! strings, quoted names, comments and dollar quotes. A text with `$1` keeps its own
//! numbers, which is how the operators `?`, `?|` and `?&` of jsonb are written.

use crate::{DatabaseError, Value};

/// A part of a text of SQL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Piece {
    /// SQL to keep as it is.
    Text(String),
    /// `?`: the next value.
    Value,
    /// `??`: the next value, as a name.
    Name,
}

/// A text of SQL in parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Parsed {
    pub(crate) pieces: Vec<Piece>,
    /// The highest `$n` of the text, when it has numbers of its own.
    pub(crate) numbered: Option<usize>,
    /// Each `)` closes a `(` of the text, and each `(` closes, outside strings and comments.
    pub(crate) balanced: bool,
    /// The text has a `--` comment, which runs to the end of its line.
    pub(crate) line_comment: bool,
    /// The text with each string empty, as `''`: a word inside a string is data.
    pub(crate) code: String,
}

/// Split the text in parts, in one pass.
pub(crate) fn parse(sql: &str) -> Result<Parsed, DatabaseError> {
    let bytes = sql.as_bytes();
    let mut pieces = Vec::new();
    let mut text = String::new();
    let mut numbered: Option<usize> = None;
    let mut depth: usize = 0;
    let mut balanced = true;
    let mut line_comment = false;
    let mut questions = Vec::new();
    let mut start = 0;
    let mut index = 0;
    let mut code = String::with_capacity(sql.len());
    let mut code_start = 0;
    // A string whose end is not sure, and so the strings after it.
    let mut unsure = false;

    let invalid = |reason: &str| DatabaseError::InvalidSql {
        reason: reason.into(),
    };

    while index < bytes.len() {
        match bytes[index] {
            b'\'' => {
                // E'..' accepts \' as a quote.
                let escapes = index > 0
                    && matches!(bytes[index - 1], b'E' | b'e')
                    && (index < 2 || !is_name(bytes[index - 2]));

                let end = closing_quote(bytes, index, b'\'', escapes)
                    .ok_or_else(|| invalid("a string never closes"))?;

                // Outside `E'..'`, a backslash is plain only with `standard_conforming_strings`
                // on, and out of a line that goes on with an `E'..'` of the line before: where
                // such a string ends is not sure, so its words stay, and those of every string
                // after it, whose quotes PostgreSQL may pair otherwise.
                unsure = unsure || (!escapes && bytes[index..end].contains(&b'\\'));

                if !unsure {
                    code.push_str(&sql[code_start..=index]);
                    code.push('\'');
                    code_start = end;
                }

                index = end;
            }
            b'"' => {
                index = closing_quote(bytes, index, b'"', false)
                    .ok_or_else(|| invalid("a quoted name never closes"))?;
            }
            b'(' => {
                depth += 1;
                index += 1;
            }
            b')' => {
                match depth.checked_sub(1) {
                    Some(open) => depth = open,
                    None => balanced = false,
                }
                index += 1;
            }
            b'-' if bytes.get(index + 1) == Some(&b'-') => {
                line_comment = true;
                // PostgreSQL ends it at a `\r` too.
                index = bytes[index..]
                    .iter()
                    .position(|byte| matches!(byte, b'\n' | b'\r'))
                    .map_or(bytes.len(), |end| index + end);
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                index = closing_comment(bytes, index)
                    .ok_or_else(|| invalid("a comment never closes"))?;
            }
            b'$' if index > 0 && is_name(bytes[index - 1]) => index += 1,
            b'$' if bytes.get(index + 1).is_some_and(u8::is_ascii_digit) => {
                let digits = bytes[index + 1..]
                    .iter()
                    .take_while(|byte| byte.is_ascii_digit())
                    .count();
                let number = sql[index + 1..index + 1 + digits]
                    .parse::<usize>()
                    .map_err(|_| invalid("a placeholder has too many digits"))?;

                numbered = Some(numbered.map_or(number, |highest| highest.max(number)));
                index += 1 + digits;
            }
            b'$' => {
                // The tag of a dollar quote has no `$` of its own.
                let tag_length = bytes[index + 1..]
                    .iter()
                    .take_while(|byte| **byte != b'$' && is_name(**byte))
                    .count();
                let tag_end = index + 1 + tag_length;

                if bytes.get(tag_end) == Some(&b'$')
                    && bytes
                        .get(index + 1)
                        .is_none_or(|byte| !byte.is_ascii_digit())
                {
                    let tag = &sql[index..=tag_end];
                    let close = sql[tag_end + 1..]
                        .find(tag)
                        .ok_or_else(|| invalid("a dollar quote never closes"))?;

                    index = tag_end + 1 + close + tag.len();
                } else {
                    index += 1;
                }
            }
            b'?' => {
                let name = bytes.get(index + 1) == Some(&b'?');

                text.push_str(&sql[start..index]);
                questions.push((pieces.len(), text.len()));
                pieces.push(Piece::Text(std::mem::take(&mut text)));
                pieces.push(if name { Piece::Name } else { Piece::Value });
                index += if name { 2 } else { 1 };
                start = index;
            }
            _ => index += 1,
        }
    }

    text.push_str(&sql[start..]);
    pieces.push(Piece::Text(text));
    code.push_str(&sql[code_start..]);

    let balanced = balanced && depth == 0;

    // A text with `$1` keeps every `?`: they are operators of jsonb.
    if numbered.is_some() {
        return Ok(Parsed {
            pieces: vec![Piece::Text(sql.to_string())],
            numbered,
            balanced,
            line_comment,
            code,
        });
    }

    pieces.retain(|piece| !matches!(piece, Piece::Text(text) if text.is_empty()));

    Ok(Parsed {
        pieces,
        numbered,
        balanced,
        line_comment,
        code,
    })
}

/// The SQL of PostgreSQL: `?` becomes `$1`, `$2`, .., and `??` its value as a quoted name.
/// The values of names leave the list.
pub(crate) fn postgres(
    sql: &str,
    values: Vec<Value>,
) -> Result<(String, Vec<Value>), DatabaseError> {
    let parsed = parse(sql)?;

    if let Some(highest) = parsed.numbered {
        if highest != values.len() {
            return Err(DatabaseError::WrongBindings {
                placeholders: highest,
                values: values.len(),
            });
        }

        return Ok((sql.to_string(), values));
    }

    let placeholders = parsed
        .pieces
        .iter()
        .filter(|piece| !matches!(piece, Piece::Text(_)))
        .count();

    if placeholders != values.len() {
        return Err(DatabaseError::WrongBindings {
            placeholders,
            values: values.len(),
        });
    }

    let mut out = String::with_capacity(sql.len() + 8);
    let mut kept = Vec::with_capacity(values.len());
    let mut values = values.into_iter();

    for piece in parsed.pieces {
        match piece {
            Piece::Text(text) => out.push_str(&text),
            Piece::Value => {
                kept.extend(values.next());
                out.push('$');
                out.push_str(&kept.len().to_string());
            }
            Piece::Name => match values.next() {
                Some(Value::Text(name)) => out.push_str(&quote_name(&name)?),
                _ => {
                    return Err(DatabaseError::InvalidSql {
                        reason: "the value of a `??` is a name, as a text".into(),
                    });
                }
            },
        }
    }

    Ok((out, kept))
}

/// A name in double quotes, part by part: `users.email` is `"users"."email"`, and `*` stays.
pub(crate) fn quote_name(name: &str) -> Result<String, DatabaseError> {
    if name.is_empty() || name.contains('\0') {
        return Err(DatabaseError::InvalidSql {
            reason: "a name is not empty".into(),
        });
    }

    let parts: Vec<String> = name
        .split('.')
        .map(|part| match part {
            "*" => "*".to_string(),
            part => format!("\"{}\"", part.replace('"', "\"\"")),
        })
        .collect();

    Ok(parts.join("."))
}

/// A byte of a name without quotes: a letter, a digit, `_`, `$` or a byte of a character
/// that is not ASCII.
fn is_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}

/// The index after the quote that closes the one at `open`. Two quotes are one inside it,
/// and with `escapes` a backslash keeps the next byte.
fn closing_quote(bytes: &[u8], open: usize, quote: u8, escapes: bool) -> Option<usize> {
    let mut index = open + 1;

    while index < bytes.len() {
        match bytes[index] {
            b'\\' if escapes => index += 2,
            byte if byte == quote => {
                if bytes.get(index + 1) == Some(&quote) {
                    index += 2;
                } else {
                    return Some(index + 1);
                }
            }
            _ => index += 1,
        }
    }

    None
}

/// The index after the `*/` that closes the comment at `open`. Comments nest, as in
/// PostgreSQL.
fn closing_comment(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut index = open;

    while index + 1 < bytes.len() {
        match (bytes[index], bytes[index + 1]) {
            (b'/', b'*') => {
                depth += 1;
                index += 2;
            }
            (b'*', b'/') => {
                depth -= 1;
                index += 2;

                if depth == 0 {
                    return Some(index);
                }
            }
            _ => index += 1,
        }
    }

    None
}

/// Whether PostgreSQL refuses to run the statement inside a transaction, as
/// `CREATE DATABASE` or `CREATE INDEX CONCURRENTLY`: behind a pooler it runs alone.
pub(crate) fn outside_transaction(sql: &str) -> bool {
    let words: Vec<String> = code_words(sql, 6);
    let starts =
        |start: &[&str]| words.iter().zip(start).filter(|(a, b)| a == b).count() == start.len();

    starts(&["VACUUM"])
        || starts(&["CREATE", "DATABASE"])
        || starts(&["DROP", "DATABASE"])
        || starts(&["ALTER", "SYSTEM"])
        || starts(&["CREATE", "TABLESPACE"])
        || starts(&["DROP", "TABLESPACE"])
        || ((starts(&["CREATE"]) || starts(&["DROP"]) || starts(&["REINDEX"]))
            && words.iter().any(|word| word == "CONCURRENTLY"))
}

/// Whether a replica may answer the statement: a `SELECT` without a lock, nor a function
/// that writes, as `nextval()`. Anything else goes to the primary. A word inside a string
/// is data, as the keys of a JSON path, `'{"into"}'`; a text that does not parse goes to
/// the primary.
pub(crate) fn is_read(sql: &str) -> bool {
    let Ok(parsed) = parse(sql) else {
        return false;
    };
    let words = code_words(&parsed.code, usize::MAX);
    // A lock on a replica is local to it, and its unlock may go to another server.
    let writes = |word: &str| {
        matches!(word, "NEXTVAL" | "SETVAL" | "SET_CONFIG")
            || word.starts_with("PG_ADVISORY_")
            || word.starts_with("PG_TRY_ADVISORY_")
    };

    matches!(
        words.first().map(String::as_str),
        Some("SELECT" | "VALUES" | "TABLE")
    ) && !words.iter().any(|word| writes(word))
        && !words.windows(2).any(|pair| {
            pair[0] == "FOR" && matches!(pair[1].as_str(), "UPDATE" | "SHARE" | "NO" | "KEY")
        })
        && !words.iter().any(|word| word == "INTO")
}

/// The first words of a statement in capitals, after its comments.
fn code_words(sql: &str, limit: usize) -> Vec<String> {
    let mut rest = sql.trim_start();

    loop {
        if let Some(line) = rest.strip_prefix("--") {
            rest = line
                .split_once('\n')
                .map_or("", |(_, rest)| rest)
                .trim_start();
        } else if let Some(block) = rest.strip_prefix("/*") {
            rest = block
                .split_once("*/")
                .map_or("", |(_, rest)| rest)
                .trim_start();
        } else {
            break;
        }
    }

    rest.split(|char: char| !char.is_ascii_alphanumeric() && char != '_')
        .filter(|word| !word.is_empty())
        .take(limit)
        .map(str::to_ascii_uppercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(value: impl serde::Serialize) -> Value {
        Value::from_serialize(value).unwrap_or(Value::Null)
    }

    fn render(sql: &str, values: Vec<Value>) -> String {
        match postgres(sql, values) {
            Ok((sql, _)) => sql,
            Err(error) => format!("error: {error}"),
        }
    }

    #[test]
    fn question_marks_become_numbers() {
        assert_eq!(
            render(
                "SELECT * FROM users WHERE id = ? AND name = ?",
                vec![json(1), json("Ana")]
            ),
            "SELECT * FROM users WHERE id = $1 AND name = $2"
        );
    }

    #[test]
    fn question_marks_inside_strings_names_comments_and_dollar_quotes_stay() {
        let sql = "SELECT '?', 'it''s ?', E'\\'?', \"a?\", $$?$$, $tag$ ? $tag$ -- ?\n/* ? /* ? */ */ FROM t WHERE a = ?";

        assert_eq!(
            render(sql, vec![json(1)]),
            "SELECT '?', 'it''s ?', E'\\'?', \"a?\", $$?$$, $tag$ ? $tag$ -- ?\n/* ? /* ? */ */ FROM t WHERE a = $1"
        );
    }

    #[test]
    fn a_dollar_inside_a_string_is_not_a_number() {
        assert_eq!(
            render("SELECT 'costs $5' WHERE id = ?", vec![json(1)]),
            "SELECT 'costs $5' WHERE id = $1"
        );
    }

    #[test]
    fn a_text_with_numbers_keeps_every_question_mark() {
        assert_eq!(
            render("SELECT * FROM users WHERE meta ? $1", vec![json("vip")]),
            "SELECT * FROM users WHERE meta ? $1"
        );
        assert_eq!(
            render("SELECT $2, $1", vec![json(1)]),
            "error: the query has 2 placeholders and 1 values"
        );
    }

    #[test]
    fn two_question_marks_are_a_quoted_name() {
        assert_eq!(
            render(
                "SELECT ?? FROM ?? WHERE id = ?",
                vec![json("users.email"), json("users"), json(7)]
            ),
            r#"SELECT "users"."email" FROM "users" WHERE id = $1"#
        );
        assert_eq!(
            render("SELECT ?? FROM users", vec![json(r#"a"b"#)]),
            r#"SELECT "a""b" FROM users"#
        );
        assert_eq!(
            render("SELECT ?? FROM users", vec![json(7)]),
            "error: the SQL is not valid: the value of a `??` is a name, as a text"
        );
    }

    #[test]
    fn the_values_must_match_the_placeholders() {
        assert_eq!(
            render("SELECT ?", Vec::new()),
            "error: the query has 1 placeholders and 0 values"
        );
    }

    #[test]
    fn what_never_closes_is_refused() {
        for sql in [
            "SELECT 'a",
            "SELECT \"a",
            "SELECT /* a",
            "SELECT $$a",
            "SELECT E'\\'",
        ] {
            assert!(
                render(sql, Vec::new()).starts_with("error: the SQL is not valid"),
                "{sql}"
            );
        }
    }

    #[test]
    fn names_with_dollars_and_other_characters_stay() {
        assert_eq!(
            render("SELECT a$b, 'ação ?' FROM t WHERE c = ?", vec![json(1)]),
            "SELECT a$b, 'ação ?' FROM t WHERE c = $1"
        );
    }

    #[test]
    fn some_statements_run_outside_a_transaction() {
        assert!(outside_transaction("CREATE DATABASE \"orders\""));
        assert!(outside_transaction(
            "-- the index\ncreate unique index concurrently idx on users (email)"
        ));
        assert!(outside_transaction("/* a */ DROP INDEX CONCURRENTLY idx"));
        assert!(outside_transaction("vacuum analyze users"));
        assert!(!outside_transaction("CREATE TABLE users (id int)"));
        assert!(!outside_transaction("SELECT 'CREATE DATABASE'"));
    }

    #[test]
    fn only_a_select_without_a_lock_is_a_read() {
        assert!(is_read("SELECT * FROM users WHERE id = ?"));
        assert!(is_read("-- users\nselect count(*) from users"));
        assert!(!is_read("SELECT * FROM users FOR UPDATE"));
        assert!(!is_read("SELECT * FROM jobs FOR NO KEY UPDATE SKIP LOCKED"));
        assert!(!is_read("SELECT nextval('orders_id_seq')"));
        assert!(!is_read("SELECT pg_try_advisory_lock(7)"));
        assert!(!is_read("SELECT pg_advisory_lock_shared(7)"));
        assert!(!is_read("SELECT pg_advisory_unlock(7)"));
        assert!(!is_read("SELECT * INTO archive FROM users"));
        assert!(!is_read(
            "WITH gone AS (DELETE FROM users RETURNING *) SELECT * FROM gone"
        ));
        assert!(!is_read("INSERT INTO users (name) VALUES (?) RETURNING id"));
    }

    #[test]
    fn a_word_inside_a_string_is_data() {
        for read in [
            r#"SELECT "meta" #>> '{"into"}' FROM "events""#,
            r#"SELECT * FROM "events" WHERE "meta" #>> '{"nextval"}' = $1"#,
            r#"SELECT * FROM "events" WHERE "meta" #>> '{"pg_advisory_lock"}' IS NULL"#,
            r#"SELECT * FROM "events" WHERE "meta" #>> '{"for"}' = "key""#,
            r"SELECT * FROM notes WHERE text = 'it''s FOR UPDATE' AND ok = E'\\'",
            r"SELECT E'it\'s FOR UPDATE', 'a FOR UPDATE'",
        ] {
            assert!(is_read(read), "{read}");
        }

        // A quote inside a comment, a name or a dollar quote opens no string: the quote at
        // the end would close it, and hide the lock.
        for not_read in [
            "SELECT 1 -- don't\nFOR UPDATE -- it's",
            "SELECT 1 /* don't */ FOR UPDATE /* it's */",
            r#"SELECT "it's" FROM t FOR UPDATE, "it's""#,
            r"SELECT E'a\'b' FOR UPDATE -- '",
            "SELECT $$'$$ FROM t FOR UPDATE -- '",
            "SELECT $tag$ ' $tag$ FROM t FOR UPDATE -- '",
            "SELECT 'abc FOR UPDATE",
            "SELECT * INTO archive FROM users WHERE name = 'a'",
        ] {
            assert!(!is_read(not_read), "{not_read}");
        }

        // Where PostgreSQL may end a string elsewhere, its words stay.
        for not_read in [
            // A string that goes on with the `E'..'` of the line before reads `\'` as a quote.
            "SELECT E'a'\n'b\\'', pg_advisory_lock(9) -- '",
            "SELECT E'x'\n'a\\'b', pg_advisory_lock(9) -- '",
            // So does any string with `standard_conforming_strings` off.
            r"SELECT 'a\'', pg_advisory_lock(7), 'b\''",
            r"SELECT 'a\'b', pg_advisory_lock(7), 'c\'d'",
            // `\r` ends a `--` comment.
            "SELECT 1 -- c\r/*\n' */, pg_advisory_lock(8), 'x' --'",
        ] {
            assert!(!is_read(not_read), "{not_read}");
        }
    }
}
