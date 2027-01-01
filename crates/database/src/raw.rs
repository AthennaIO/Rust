use std::fmt;
use std::panic::Location;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::ordinal;
use crate::transaction::Scope;
use crate::{Connection, DatabaseError, Record, Statement, Value};

/// The text of a query of [`Database::raw()`](crate::Database::raw).
///
/// A text written in the code converts by itself. A text built while the program runs,
/// as with `format!`, needs `RawSql::unchecked()`, so a value never ends inside the SQL by
/// accident: pass values with `bind()`, and names with `??`.
///
/// # Examples
///
/// ```
/// use athenna_database::RawSql;
///
/// let column = "email";
/// let sql = RawSql::unchecked(format!("SELECT {column} FROM users"));
///
/// assert_eq!(sql.as_str(), "SELECT email FROM users");
/// assert_eq!(RawSql::from("SELECT 1").as_str(), "SELECT 1");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSql(String);

impl RawSql {
    /// A text built while the program runs. Never put a value of a user in it: pass values
    /// with `bind()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::RawSql;
    ///
    /// let order = "created_at";
    /// let sql = RawSql::unchecked(format!("SELECT * FROM users ORDER BY {order}"));
    /// ```
    pub fn unchecked(sql: impl Into<String>) -> Self {
        Self(sql.into())
    }

    /// The text.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::RawSql;
    ///
    /// assert_eq!(RawSql::from("SELECT 1").as_str(), "SELECT 1");
    /// ```
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&'static str> for RawSql {
    fn from(sql: &'static str) -> Self {
        Self(sql.to_string())
    }
}

/// Where a query runs.
#[derive(Clone)]
pub(crate) enum Target {
    /// A connection, or the transaction of the task on it.
    Connection(Result<Connection, DatabaseError>),
    /// A transaction of `start_transaction()`.
    Transaction(Connection, Scope),
}

/// A query of SQL and its values, from `Database::raw()`. Each `?` takes the next value
/// of `bind()`, and each `??` the next one as a name.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::Database;
///
/// # async fn example() -> Result<(), athenna_database::DatabaseError> {
/// let users = Database::raw("SELECT * FROM users WHERE company_id = ? AND email = ?")
///     .bind(7)
///     .bind("ana@example.com")
///     .fetch_all()
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a query does nothing until it runs, as with `fetch_all()` or `execute()`"]
pub struct Raw {
    target: Target,
    sql: RawSql,
    values: Vec<Value>,
    error: Option<DatabaseError>,
    place: &'static Location<'static>,
    primary: bool,
    timeout: Option<Duration>,
}

impl fmt::Debug for Raw {
    /// The text and how many values, never the values.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Raw")
            .field("sql", &self.sql.as_str())
            .field("values", &self.values.len())
            .finish_non_exhaustive()
    }
}

impl Raw {
    /// A query written at the place of the caller, for the log of queries.
    #[track_caller]
    pub(crate) fn new(target: Target, sql: RawSql) -> Self {
        Self {
            target,
            sql,
            values: Vec::new(),
            error: None,
            place: Location::caller(),
            primary: false,
            timeout: None,
        }
    }

    /// The value of the next placeholder. Any value that `serde` writes works: it takes
    /// the type of its column, so a text works for a `uuid`, a date or an enum, and a
    /// struct for a `jsonb`. A text for a `jsonb` is JSON already.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::raw("INSERT INTO users (id, name, meta, created_at) VALUES (?, ?, ?, ?)")
    ///     .bind("0194d4d6-6f6c-7cc4-9a43-6b0b1bdb2f50")
    ///     .bind("Ana")
    ///     .bind(json!({ "plan": "pro" }))
    ///     .bind("2025-01-31T10:00:00Z")
    ///     .execute()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn bind(mut self, value: impl Serialize) -> Self {
        match Value::from_serialize(value) {
            Ok(value) => self.values.push(value),
            Err(_) => {
                self.error.get_or_insert(DatabaseError::InvalidValue {
                    position: ordinal(self.values.len() + 1),
                    expected: "value that serde writes".into(),
                });
            }
        }
        self
    }

    /// Read this query from the primary, even when the connection has replicas: for a row
    /// that another request has just written, which a replica may not have yet. The next
    /// reads go to the replicas as before. Without replicas, or inside a transaction, it
    /// changes nothing.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let order = Database::raw("SELECT * FROM orders WHERE id = ?")
    ///     .bind(7)
    ///     .use_write_connection()
    ///     .fetch_one()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn use_write_connection(mut self) -> Self {
        self.primary = true;
        self
    }

    /// The most time that PostgreSQL may take to run the query: past it, the query stops with
    /// [`DatabaseError::QueryTimeout`]. See
    /// [`QueryBuilder::timeout()`](crate::QueryBuilder::timeout).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    /// use std::time::Duration;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let totals = Database::raw("SELECT status, count(*) FROM orders GROUP BY status")
    ///     .timeout(Duration::from_secs(5))
    ///     .fetch_all()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// The statement and where it runs, or the first error of `bind()`.
    fn parts(self) -> Result<(Target, Statement), DatabaseError> {
        if let Some(error) = self.error {
            return Err(error);
        }

        let statement = Statement::new(self.sql.0, self.values)
            .at(self.place)
            .limited(self.timeout);
        let statement = if self.primary {
            statement.on_primary()
        } else {
            statement
        };

        Ok((self.target, statement))
    }

    /// Every row of the result.
    ///
    /// # Errors
    ///
    /// The error of the database, as [`DatabaseError::UniqueViolation`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// for user in Database::raw("SELECT * FROM users").fetch_all().await? {
    ///     println!("{}", user["name"]);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn fetch_all(self) -> Result<Vec<Record>, DatabaseError> {
        let (target, statement) = self.parts()?;

        match target {
            Target::Connection(connection) => connection?.fetch(statement).await,
            Target::Transaction(connection, scope) => connection.fetch_in(&scope, statement).await,
        }
    }

    /// The first row of the result.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::NotFoundData`] when there is none, a 404 in a request.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let user = Database::raw("SELECT * FROM users WHERE id = ?").bind(7).fetch_one().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn fetch_one(self) -> Result<Record, DatabaseError> {
        let connection = self.connection_name();

        self.fetch_optional()
            .await?
            .ok_or(DatabaseError::NotFoundData { connection })
    }

    /// The first row of the result, `None` when there is none.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let user = Database::raw("SELECT * FROM users WHERE email = ?")
    ///     .bind("ana@example.com")
    ///     .fetch_optional()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn fetch_optional(self) -> Result<Option<Record>, DatabaseError> {
        Ok(self.fetch_all().await?.into_iter().next())
    }

    /// The first column of the first row, converted to the type asked, as a `count(*)`.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::NotFoundData`] when there is no row, and [`DatabaseError::Decode`]
    /// when the value does not convert.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let total: i64 = Database::raw("SELECT count(*) FROM users").scalar().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn scalar<T: DeserializeOwned>(self) -> Result<T, DatabaseError> {
        let record = self.fetch_one().await?;
        let column = record.columns().next().unwrap_or_default().to_string();

        record.get(&column)
    }

    /// Run the query, and return how many rows it changed.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let changed = Database::raw("UPDATE users SET active = false WHERE id = ?")
    ///     .bind(7)
    ///     .execute()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn execute(self) -> Result<u64, DatabaseError> {
        let (target, statement) = self.parts()?;

        match target {
            Target::Connection(connection) => connection?.execute(statement).await,
            Target::Transaction(connection, scope) => {
                connection.execute_in(&scope, statement).await
            }
        }
    }

    /// Every row, converted to a type with its columns, as a struct of
    /// `#[derive(Deserialize)]`.
    ///
    /// # Errors
    ///
    /// The error of the database, and [`DatabaseError::Decode`] when a row does not
    /// convert.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct User {
    ///     id: i64,
    ///     name: String,
    /// }
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let users: Vec<User> = Database::raw("SELECT id, name FROM users").fetch_all_as().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn fetch_all_as<T: DeserializeOwned>(self) -> Result<Vec<T>, DatabaseError> {
        self.fetch_all()
            .await?
            .iter()
            .map(Record::deserialize)
            .collect()
    }

    /// The first row, converted to a type with its columns.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::NotFoundData`] when there is none, and [`DatabaseError::Decode`]
    /// when it does not convert.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct User {
    ///     name: String,
    /// }
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let user: User = Database::raw("SELECT name FROM users WHERE id = ?").bind(7).fetch_one_as().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn fetch_one_as<T: DeserializeOwned>(self) -> Result<T, DatabaseError> {
        self.fetch_one().await?.deserialize()
    }

    /// The first row converted to a type with its columns, `None` when there is none.
    ///
    /// # Errors
    ///
    /// The error of the database, and [`DatabaseError::Decode`] when it does not convert.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct User {
    ///     name: String,
    /// }
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let user: Option<User> = Database::raw("SELECT name FROM users WHERE id = ?")
    ///     .bind(7)
    ///     .fetch_optional_as()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn fetch_optional_as<T: DeserializeOwned>(self) -> Result<Option<T>, DatabaseError> {
        self.fetch_optional()
            .await?
            .map(|record| record.deserialize())
            .transpose()
    }

    /// The name of the connection, for an error.
    fn connection_name(&self) -> String {
        match &self.target {
            Target::Connection(Ok(connection)) | Target::Transaction(connection, _) => {
                connection.name().to_string()
            }
            Target::Connection(Err(_)) => String::new(),
        }
    }
}
