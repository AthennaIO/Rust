use athenna_common::{Error, Exception};

/// What can go wrong with a database.
///
/// Each one becomes an [`Exception`](struct@athenna_common::Exception) with its code, so a
/// violation of a unique index answers 409 in a request without a `match`. The SQL may
/// appear in a message; the values and the password never do.
///
/// # Examples
///
/// ```
/// use athenna_database::DatabaseError;
///
/// let error = DatabaseError::NotFoundData {
///     connection: "postgres".into(),
/// };
///
/// assert_eq!(error.to_string(), "data not found in the database");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum DatabaseError {
    /// The connection is not in `database.connections`.
    #[error("the connection `{connection}` is not in the configuration `database.connections`")]
    #[exception(
        code = "E_NOT_IMPLEMENTED_CONFIG_ERROR",
        help = "Add the connection to `database.connections` in the configuration of database."
    )]
    NotConfigured {
        /// The name of the connection.
        connection: String,
    },

    /// No driver has this name.
    #[error("the driver `{driver}` does not exist")]
    #[exception(
        code = "E_NOT_FOUND_DRIVER_ERROR",
        help = "Use `postgres` with the feature `postgres`, or create the driver with `DriverFactory::create_driver()`."
    )]
    DriverNotFound {
        /// The name of the driver.
        driver: String,
    },

    /// The driver does not do this.
    #[error("the driver `{driver}` does not implement `{method}`")]
    #[exception(
        code = "E_NOT_IMPLEMENTED_METHOD_ERROR",
        help = "Use a driver that implements it, or implement it in your driver."
    )]
    NotSupported {
        /// The name of the driver.
        driver: String,
        /// What was asked.
        method: &'static str,
    },

    /// An option of the connection has a value that is not valid.
    #[error("the option `{option}` of the connection `{connection}` is not valid: {reason}")]
    #[exception(help = "Fix the option in `database.connections`.")]
    InvalidOption {
        /// The name of the connection.
        connection: String,
        /// The option.
        option: &'static str,
        /// Why.
        reason: String,
    },

    /// The database could not be reached, or the connection was lost.
    #[error("the connection `{connection}` failed: {reason}")]
    #[exception(
        code = "E_NOT_CONNECTED_ERROR",
        help = "Check that the database is up and that the host, the port, the user and the password of the connection are right."
    )]
    NotConnected {
        /// The name of the connection.
        connection: String,
        /// Why, without the password.
        reason: String,
    },

    /// A query that must find a row found none.
    #[error("data not found in the database")]
    #[exception(
        status = 404,
        code = "E_NOT_FOUND_DATA_ERROR",
        help = "Use the `optional` form of the query when the row may not exist."
    )]
    NotFoundData {
        /// The name of the connection.
        connection: String,
    },

    /// A query of a model that must find a row found none, as `User::find_or_fail(7)`.
    /// The message names the model, never the key or the condition.
    #[error("{model} not found in the database")]
    #[exception(
        status = 404,
        code = "E_NOT_FOUND_DATA_ERROR",
        help = "Use `find()`, which returns `None`, when the row may not exist."
    )]
    ModelNotFound {
        /// The name of the model, as `User`.
        model: String,
        /// The name of the connection.
        connection: String,
    },

    /// A value repeats one of a unique index.
    #[error("{}", violation("unique", .constraint, .table, .columns.join(", ")))]
    #[exception(
        status = 409,
        code = "E_UNIQUE_VIOLATION",
        help = "A row with the same value already exists. Persist a different value, or handle the conflict."
    )]
    UniqueViolation {
        /// The table, when the database says it.
        table: Option<String>,
        /// The columns of the index, when the database says them.
        columns: Vec<String>,
        /// The name of the index.
        constraint: Option<String>,
    },

    /// A column that does not accept `NULL` received none.
    #[error("{}", violation("not-null", &None, .table, .column.clone().unwrap_or_default()))]
    #[exception(
        status = 422,
        code = "E_NOT_NULL_VIOLATION",
        help = "Give the column a value before persisting."
    )]
    NotNullViolation {
        /// The table.
        table: Option<String>,
        /// The column.
        column: Option<String>,
    },

    /// A foreign key points to a row that does not exist, or a row that others point to was
    /// deleted.
    #[error("{}", violation("foreign key", .constraint, .table, .column.clone().unwrap_or_default()))]
    #[exception(
        status = 409,
        code = "E_FOREIGN_KEY_VIOLATION",
        help = "Make sure the related row exists, and is not deleted while other rows point to it."
    )]
    ForeignKeyViolation {
        /// The table.
        table: Option<String>,
        /// The column.
        column: Option<String>,
        /// The name of the foreign key.
        constraint: Option<String>,
    },

    /// A value breaks a `CHECK` of the table.
    #[error("{}", violation("check", .constraint, .table, String::new()))]
    #[exception(
        status = 422,
        code = "E_CHECK_VIOLATION",
        help = "Persist a value that respects the check of the table."
    )]
    CheckViolation {
        /// The table.
        table: Option<String>,
        /// The name of the check.
        constraint: Option<String>,
    },

    /// A query took longer than its `.timeout()`, or the `statement_timeout` of its
    /// connection.
    #[error(
        "the query took longer than its `.timeout()`, or the `statement_timeout` of the \
         connection `{connection}`"
    )]
    #[exception(
        code = "E_QUERY_TIMEOUT",
        help = "Make the query faster, with an index or a smaller result, or give it more time with `.timeout()` or `statement_timeout`."
    )]
    QueryTimeout {
        /// The name of the connection.
        connection: String,
    },

    /// A lock was not acquired in time.
    #[error(r#"the lock "{name}" was not acquired in time"#)]
    #[exception(
        code = "E_LOCK_TIMEOUT_ERROR",
        help = "Another process holds the lock: wait longer, or hold it for less time."
    )]
    LockTimeout {
        /// The name of the lock.
        name: String,
    },

    /// A value does not fit the type of its placeholder, as a text that is not a UUID for a
    /// `uuid` column.
    #[error("the {position} value is not a `{expected}`")]
    #[exception(
        status = 422,
        code = "E_INVALID_VALUE",
        help = "Send a value of the type of the column."
    )]
    InvalidValue {
        /// Which value, as `1st`.
        position: String,
        /// The type of the database.
        expected: String,
    },

    /// A type of the database that Athenna does not convert.
    #[error("the type `{kind}` of {place} is not supported")]
    #[exception(
        code = "E_UNSUPPORTED_TYPE",
        help = "Cast it to a supported type in the SQL, as `?::text` for a value or `column::text` in the select."
    )]
    UnsupportedType {
        /// The type of the database.
        kind: String,
        /// Where, as `the 2nd value` or `the column "shape"`.
        place: String,
    },

    /// A method received data that another method takes, as a list in `create()`.
    #[error("`{method}()` does not take this data: use `{instead}()`")]
    #[exception(
        code = "E_WRONG_METHOD_ERROR",
        help = "Send one row to `create()` and a list of rows to `create_many()`."
    )]
    WrongMethod {
        /// The method called.
        method: String,
        /// The method that takes the data.
        instead: String,
    },

    /// The text of a query is not valid, as a quote that never closes.
    #[error("the SQL is not valid: {reason}")]
    #[exception(help = "Fix the text of the query.")]
    InvalidSql {
        /// Why.
        reason: String,
    },

    /// The query has more or fewer values than placeholders.
    #[error("the query has {placeholders} placeholders and {values} values")]
    #[exception(help = "Give one `bind()` for each `?` and each `??`.")]
    WrongBindings {
        /// The `?` and `??` of the text.
        placeholders: usize,
        /// The values given.
        values: usize,
    },

    /// A row or a value does not convert to the type asked.
    #[error("the result does not convert to the type asked: {reason}")]
    #[exception(help = "Read it with a type that has the columns and the types of the result.")]
    Decode {
        /// Why.
        reason: String,
    },

    /// Any other error of the database, with its code, as `42P01` for a table that does
    /// not exist.
    #[error("the query failed: {message}")]
    #[exception(code = "E_QUERY_ERROR")]
    Query {
        /// The code of the database, as `42P01`.
        code: Option<String>,
        /// The message of the database. It never has the values.
        message: String,
    },

    /// An error of a driver of the project.
    #[error("the driver `{driver}` failed: {reason}")]
    #[exception(code = "E_DATABASE_DRIVER_ERROR")]
    Driver {
        /// The name of the driver.
        driver: String,
        /// Why.
        reason: String,
    },
}

/// The message of a violation, as `unique constraint "users_email_key" violated on table
/// "users" for column(s) [email]`.
fn violation(
    kind: &str,
    constraint: &Option<String>,
    table: &Option<String>,
    columns: String,
) -> String {
    let mut message = format!("{kind} constraint");

    if let Some(constraint) = constraint {
        message.push_str(&format!(r#" "{constraint}""#));
    }

    message.push_str(" violated");

    if let Some(table) = table {
        message.push_str(&format!(r#" on table "{table}""#));
    }

    if !columns.is_empty() {
        message.push_str(&format!(" for column(s) [{columns}]"));
    }

    message
}

/// `1st`, `2nd`, `3rd`, `4th`, .., for the position of a value.
pub(crate) fn ordinal(position: usize) -> String {
    let suffix = match (position % 10, position % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };

    format!("{position}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinals_have_their_suffix() {
        let ordinals: Vec<String> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 101, 111]
            .into_iter()
            .map(ordinal)
            .collect();

        assert_eq!(
            ordinals,
            [
                "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "101st",
                "111th"
            ]
        );
    }

    #[test]
    fn a_violation_says_what_the_database_said() {
        let error = DatabaseError::UniqueViolation {
            table: Some("users".into()),
            columns: vec!["email".into()],
            constraint: Some("users_email_key".into()),
        };

        assert_eq!(
            error.to_string(),
            r#"unique constraint "users_email_key" violated on table "users" for column(s) [email]"#
        );
    }
}
