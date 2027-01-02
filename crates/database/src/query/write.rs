//! The writes of a query: `create`, `create_many`, `create_or_*`, `upsert`, `update`,
//! `delete`, `increment`, `decrement`, and the changes inside a JSON column.

use std::fmt;
use std::future::{Future, IntoFuture};
use std::pin::Pin;
use std::time::Duration;

use serde::Serialize;

use super::QueryBuilder;
use super::compile::{self, Conflict, Rows};
use super::condition::{Expr, Operand, RawExpr};
use super::name::{self, JsonKey};
use crate::raw::Target;
pub(crate) use crate::value::Row;
use crate::value::Rows as Shape;
use crate::{DatabaseError, RawSql, Record, Statement, Value};

/// The most rows of one `INSERT`. PostgreSQL takes up to 65,535 values in a statement; a
/// fixed size keeps the texts few, so their plans stay in the cache.
const BATCH_ROWS: usize = 1_000;

/// The most values of one statement in PostgreSQL.
const MAX_VALUES: usize = 65_535;

/// A future of a write, boxed so it can be a field of `IntoFuture`.
type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, DatabaseError>> + Send + 'a>>;

impl QueryBuilder {
    /// Insert one row: a struct that implements `Serialize`, or a `json!` object. A column
    /// it does not have takes its default. Returns the row as the database wrote it, with
    /// its id and its defaults, and with the columns of `select()` when there is one.
    ///
    /// # Errors
    ///
    /// The error of the database, as [`DatabaseError::UniqueViolation`] (a 409), or
    /// [`DatabaseError::WrongMethod`] for a list, which goes to [`QueryBuilder::create_many()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let user = Database::table("users")
    ///     .create(json!({ "name": "Ana", "email": "ana@example.com" }))
    ///     .await?;
    ///
    /// let id: i64 = user.get("id")?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn create(self, row: impl Serialize) -> Create {
        Create {
            rows: one_row(row, "create"),
            builder: self,
            sets: Vec::new(),
        }
    }

    /// Insert many rows, in one `INSERT` for each thousand rows, and return them. With more
    /// than one `INSERT`, they run in a transaction, or a savepoint of the transaction they
    /// are in: every row is written, or none.
    ///
    /// # Errors
    ///
    /// The error of the database, or [`DatabaseError::WrongMethod`] for one row, which goes
    /// to [`QueryBuilder::create()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let users = Database::table("users")
    ///     .create_many(json!([{ "name": "Ana" }, { "name": "Lima" }]))
    ///     .await?;
    ///
    /// assert_eq!(users.len(), 2);
    /// # Ok(())
    /// # }
    /// ```
    pub fn create_many(self, rows: impl Serialize) -> CreateMany {
        CreateMany {
            rows: many_rows(rows),
            builder: self,
            sets: Vec::new(),
        }
    }

    /// Change the first row that matches the filters, or insert the row when none does. When
    /// another request inserts the same row at the same time, its row is changed instead,
    /// as `updateOrCreate` of Laravel: give the columns of the filters a unique index, or two
    /// requests at the same time may both insert. When another request changes the row at the
    /// same time, this one waits for it and then changes the row too.
    ///
    /// # Errors
    ///
    /// The error of the database, as [`DatabaseError::UniqueViolation`] when the row hits a
    /// unique index that the filters do not look at, or [`DatabaseError::InvalidSql`] for a
    /// query that cannot write, as one with `join()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let user = Database::table("users")
    ///     .filter(col("email").eq("ana@example.com"))
    ///     .create_or_update(json!({ "email": "ana@example.com", "name": "Ana" }))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn create_or_update(self, row: impl Serialize) -> Result<Record, DatabaseError> {
        let row = one_row(row, "create_or_update")?;
        let sets: Vec<(String, Expr)> = row
            .iter()
            .map(|(column, value)| (column.clone(), Expr::Value(value.clone())))
            .collect();
        let update = compile::update(self.checked()?, "create_or_update", &sets, Rows::First)?;

        if let Some(record) = self.write(self.statement(update)).await?.into_iter().next() {
            return Ok(record);
        }

        // An `UPDATE` sees the rows of its start: a row that another request changed while
        // this one waited for its lock is left out.
        if self.clone().use_write_connection().exists().await?
            && let Some(record) = self.update_locked(&sets).await?
        {
            return Ok(record);
        }

        let rows = [row];

        if let Some(record) = self.insert_one(&rows, Conflict::Ignore).await? {
            return Ok(record);
        }

        // Another request inserted it first: change its row.
        if let Some(record) = self.update_locked(&sets).await? {
            return Ok(record);
        }

        self.insert_or_its_error(&rows).await
    }

    /// Lock the first row that matches, then change it, in a transaction, as
    /// `update_or_create` of Django: the change starts after the lock, so it sees the row
    /// as the last request left it. `None` when no row matches any more.
    async fn update_locked(
        &self,
        sets: &[(String, Expr)],
    ) -> Result<Option<Record>, DatabaseError> {
        let lock = self.statement(compile::lock_first(self.checked()?, "create_or_update")?);
        let change = |row: Record| -> Result<Statement, DatabaseError> {
            let oid: String = row.get("tableoid")?;
            let ctid: String = row.get("ctid")?;
            let rows = Rows::At(&oid, &ctid);
            let sql = compile::update(self.checked()?, "create_or_update", sets, rows)?;

            Ok(self.statement(sql))
        };

        match &self.target {
            Target::Connection(connection) => {
                let connection = connection.clone()?;
                let inside = connection.clone();

                connection
                    .transaction(|| locked(inside.clone(), lock.clone(), &change))
                    .await
            }
            Target::Transaction(connection, scope) => {
                let body = locked(connection.clone(), lock, &change);

                crate::transaction::within(scope.clone(), body).await
            }
        }
    }

    /// Insert the row only when no row matches the filters, and nothing when the insert
    /// hits a unique index (`ON CONFLICT DO NOTHING`). Returns the new row, or `None`. Without
    /// a filter, any row of the table counts as a match.
    ///
    /// # Errors
    ///
    /// The error of the database, or [`DatabaseError::InvalidSql`] for a query that cannot
    /// write, as one with `join()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let created = Database::table("users")
    ///     .filter(col("email").eq("ana@example.com"))
    ///     .create_or_ignore(json!({ "email": "ana@example.com", "name": "Ana" }))
    ///     .await?;
    ///
    /// if created.is_none() {
    ///     println!("Ana was already there");
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn create_or_ignore(
        self,
        row: impl Serialize,
    ) -> Result<Option<Record>, DatabaseError> {
        let rows = [one_row(row, "create_or_ignore")?];

        // A query that cannot write fails before its read, as when no row exists.
        compile::writable(self.checked()?, "create_or_ignore")?;

        // A replica may not have the row yet.
        if self.clone().use_write_connection().exists().await? {
            return Ok(None);
        }

        self.insert_one(&rows, Conflict::Ignore).await
    }

    /// The first row that matches the filters, or the row inserted when none does. When
    /// another request inserts it at the same time, its row comes back: a unique index never
    /// turns the race into an error.
    ///
    /// # Errors
    ///
    /// The error of the database, as [`DatabaseError::UniqueViolation`] when the row hits a
    /// unique index that the filters do not look at, or [`DatabaseError::InvalidSql`] for a
    /// query that cannot write, as one with `join()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let tag = Database::table("tags")
    ///     .filter(col("slug").eq("rust"))
    ///     .create_or_first(json!({ "slug": "rust", "name": "Rust" }))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn create_or_first(self, row: impl Serialize) -> Result<Record, DatabaseError> {
        let rows = [one_row(row, "create_or_first")?];

        // A query that cannot write fails before its read, as when no row exists.
        compile::writable(self.checked()?, "create_or_first")?;

        // A replica may not have the row of another request yet.
        if let Some(record) = self.clone().use_write_connection().find().await? {
            return Ok(record);
        }

        if let Some(record) = self.insert_one(&rows, Conflict::Ignore).await? {
            return Ok(record);
        }

        if let Some(record) = self.clone().use_write_connection().find().await? {
            return Ok(record);
        }

        self.insert_or_its_error(&rows).await
    }

    /// Insert the rows, and change the ones whose `unique` columns are already in the
    /// table: one atomic statement, `INSERT .. ON CONFLICT (..) DO UPDATE`, so two requests
    /// never both insert. The `unique` columns need a unique index; the `update` columns
    /// take the values of the new row, and with none the row is left as it was. Returns how
    /// many rows were inserted or changed.
    ///
    /// # Errors
    ///
    /// The error of the database, as a unique index missing on the `unique` columns.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// Database::table("flights")
    ///     .upsert(
    ///         json!([
    ///             { "departure": "Lima", "destination": "Quito", "price": 99 },
    ///             { "departure": "Quito", "destination": "Lima", "price": 150 },
    ///         ]),
    ///         ["departure", "destination"],
    ///         ["price"],
    ///     )
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn upsert<U, C>(
        self,
        rows: impl Serialize,
        unique: U,
        update: C,
    ) -> Result<u64, DatabaseError>
    where
        U: IntoIterator,
        U::Item: Into<String>,
        C: IntoIterator,
        C::Item: Into<String>,
    {
        let rows = match Shape::of(rows)? {
            Shape::One(row) => vec![row],
            Shape::Many(rows) => rows,
            Shape::Other => return Err(not_a_row("upsert")),
        };
        let unique: Vec<String> = unique.into_iter().map(Into::into).collect();
        let update: Vec<String> = update.into_iter().map(Into::into).collect();

        if unique.is_empty() {
            return Err(DatabaseError::InvalidSql {
                reason: "`upsert()` needs the columns of a unique index".into(),
            });
        }

        let conflict = Conflict::Update {
            unique: &unique,
            update: &update,
        };
        let statements = self.batches("upsert", &rows, &[], &conflict, false)?;

        Ok(self.in_order(statements, false).await?.1)
    }

    /// Change the rows that match, and return them as they are after the change, with the
    /// columns of `select()` and in the order of `order_by()`. `set()` after it writes a
    /// column with an expression.
    ///
    /// A row comes back even when the change makes it stop matching the filters.
    ///
    /// # Errors
    ///
    /// The error of the database, or [`DatabaseError::InvalidSql`] for a query with `limit()`
    /// or `offset()`, which an `UPDATE` of PostgreSQL does not have: filter by a subquery. A
    /// query with `join()`, `group_by()` or `having()` is refused the same way.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let changed = Database::table("users")
    ///     .filter(col("id").eq(7))
    ///     .update(json!({ "name": "Lima" }))
    ///     .set("updated_at", raw("now()"))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn update(self, row: impl Serialize) -> Update {
        Update {
            row: one_row(row, "update"),
            builder: self,
            sets: Vec::new(),
            json: Vec::new(),
        }
    }

    /// Merge the keys of the object into the JSON column of the rows that match, in one
    /// `UPDATE`, and return the rows: each key replaces its value, a nested object too, and
    /// the other keys stay. A `NULL` column, or a JSON `null`, is `{}`. Two merges at once
    /// both stay.
    ///
    /// # Errors
    ///
    /// The errors of [`QueryBuilder::update()`], or [`DatabaseError::InvalidSql`] when the
    /// value is not an object, or when the column changes twice, as a merge and an increment
    /// of it in one `UPDATE`: run them one after the other.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let crawled = Database::table("jobs")
    ///     .filter(col("id").eq(7))
    ///     .merge_json("meta", json!({ "crawled": true }))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn merge_json(self, column: impl Into<String>, object: impl Serialize) -> Update {
        self.update(serde_json::json!({}))
            .merge_json(column, object)
    }

    /// Add to the number at the JSON path of the rows that match, in one `UPDATE`, and
    /// return the rows: a missing key, a JSON `null` or a `NULL` column count as `0`, and
    /// the objects on the way are made, in place of a JSON `null` too. A number or a text on
    /// the way is left as it is, with the row unchanged. Two increments at once both count.
    ///
    /// # Errors
    ///
    /// The errors of [`QueryBuilder::update()`], the error of the database when the value at
    /// the path is a text that is not a number, or [`DatabaseError::InvalidSql`] for a path
    /// without `->` or with `*`, for `None`, or when the column changes twice in one
    /// `UPDATE`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let viewed = Database::table("posts")
    ///     .filter(col("id").eq(7))
    ///     .increment_json("meta->stats->views", 1)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn increment_json(self, path: impl AsRef<str>, by: impl Serialize) -> Update {
        self.update(serde_json::json!({})).increment_json(path, by)
    }

    /// Subtract from the number at the JSON path, as [`QueryBuilder::increment_json()`].
    ///
    /// # Errors
    ///
    /// The errors of [`QueryBuilder::increment_json()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let used = Database::table("plans")
    ///     .filter(col("id").eq(7))
    ///     .decrement_json("meta->credits", 5)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn decrement_json(self, path: impl AsRef<str>, by: impl Serialize) -> Update {
        self.update(serde_json::json!({})).decrement_json(path, by)
    }

    /// Delete the rows that match, and return how many. Without a filter, every row goes.
    ///
    /// # Errors
    ///
    /// The error of the database, or [`DatabaseError::InvalidSql`] for a query with `limit()`,
    /// `offset()`, `order_by()`, `join()`, `group_by()` or `having()`, which a `DELETE` of
    /// PostgreSQL does not have: filter by a subquery.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let removed = Database::table("sessions")
    ///     .filter(col("expires_at").lt(raw("now()")))
    ///     .delete()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn delete(self) -> Result<u64, DatabaseError> {
        let sql = compile::delete(self.checked()?)?;

        self.execute(self.statement(sql)).await
    }

    /// Add to a column of the rows that match, in the database, so two requests at the same
    /// time both count. Returns how many rows changed.
    ///
    /// # Errors
    ///
    /// The error of the database, or [`DatabaseError::InvalidSql`] for `None` as the amount,
    /// or a query with `limit()`, `offset()`, `join()`, `group_by()` or `having()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// Database::table("posts").filter(col("id").eq(7)).increment("views", 1).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn increment(
        self,
        column: impl AsRef<str>,
        by: impl Serialize,
    ) -> Result<u64, DatabaseError> {
        self.add(column.as_ref(), by, false, "increment").await
    }

    /// Subtract from a column of the rows that match, in the database. Returns how many rows
    /// changed.
    ///
    /// # Errors
    ///
    /// The error of the database, or [`DatabaseError::InvalidSql`] for `None` as the amount,
    /// or a query with `limit()`, `offset()`, `join()`, `group_by()` or `having()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// Database::table("stock").filter(col("id").eq(7)).decrement("quantity", 2).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn decrement(
        self,
        column: impl AsRef<str>,
        by: impl Serialize,
    ) -> Result<u64, DatabaseError> {
        self.add(column.as_ref(), by, true, "decrement").await
    }

    async fn add(
        self,
        column: &str,
        by: impl Serialize,
        subtract: bool,
        method: &str,
    ) -> Result<u64, DatabaseError> {
        let by = Value::from_serialize(by)?;
        let sql = compile::increment(self.checked()?, method, column, by, subtract)?;

        self.execute(self.statement(sql)).await
    }

    /// The query, or the first mistake of its building.
    fn checked(&self) -> Result<&super::Query, DatabaseError> {
        match &self.error {
            Some(error) => Err(error.clone()),
            None => Ok(&self.query),
        }
    }

    /// The `INSERT`s of the rows, a thousand rows each, or fewer when the rows have many
    /// columns.
    pub(super) fn batches(
        &self,
        method: &str,
        rows: &[Row],
        sets: &[(String, Expr)],
        conflict: &Conflict<'_>,
        returning: bool,
    ) -> Result<Vec<Statement>, DatabaseError> {
        let query = self.checked()?;
        let per_row = rows.iter().map(Row::len).max().unwrap_or_default()
            + sets.iter().map(|(_, expr)| values_of(expr)).sum::<usize>();
        // The values of `select_raw()` go once in each `RETURNING`.
        let returned = match returning {
            true => compile::returning_values(query)?,
            false => 0,
        };
        let size = (MAX_VALUES.saturating_sub(returned) / per_row.max(1)).clamp(1, BATCH_ROWS);
        let mut statements = Vec::new();

        for batch in rows.chunks(size) {
            // Rows without columns are `DEFAULT VALUES`, one at a time.
            if sets.is_empty() && batch.iter().all(Row::is_empty) {
                for row in batch {
                    let row = std::slice::from_ref(row);
                    let sql = compile::insert(query, method, row, sets, conflict, returning)?;

                    statements.push(self.statement(sql));
                }

                continue;
            }

            let sql = compile::insert(query, method, batch, sets, conflict, returning)?;

            statements.push(self.statement(sql));
        }

        Ok(statements)
    }

    /// Run the statements in order, in a transaction when they are more than one: the rows
    /// they return, and how many rows they changed.
    async fn in_order(
        &self,
        statements: Vec<Statement>,
        returning: bool,
    ) -> Result<(Vec<Record>, u64), DatabaseError> {
        match (&self.target, statements.len()) {
            (_, 0) => Ok((Vec::new(), 0)),
            (Target::Connection(connection), count) if count > 1 => {
                let connection = connection.clone()?;
                let inside = connection.clone();

                connection
                    .transaction(move || {
                        run_all(inside.clone(), None, statements.clone(), returning)
                    })
                    .await
            }
            (Target::Connection(connection), _) => {
                run_all(connection.clone()?, None, statements, returning).await
            }
            // A savepoint, since a value refused before the database ends no transaction.
            (Target::Transaction(connection, scope), count) if count > 1 => {
                let body = run_all(connection.clone(), None, statements, returning);

                crate::transaction::within(scope.clone(), body).await
            }
            (Target::Transaction(connection, scope), _) => {
                run_all(
                    connection.clone(),
                    Some(scope.clone()),
                    statements,
                    returning,
                )
                .await
            }
        }
    }

    /// Run one `INSERT` of the rows, with `RETURNING`: its row, or `None` when it was skipped.
    async fn insert_one(
        &self,
        rows: &[Row],
        conflict: Conflict<'_>,
    ) -> Result<Option<Record>, DatabaseError> {
        let sql = compile::insert(self.checked()?, "create", rows, &[], &conflict, true)?;

        Ok(self.write(self.statement(sql)).await?.into_iter().next())
    }

    /// Insert without `ON CONFLICT`: the row, or the error of the unique index that won.
    async fn insert_or_its_error(&self, rows: &[Row]) -> Result<Record, DatabaseError> {
        let connection = self.connection_name();

        self.insert_one(rows, Conflict::Fail)
            .await?
            .ok_or(DatabaseError::NotFoundData { connection })
    }

    /// Run a statement that writes and returns rows.
    async fn write(&self, statement: Statement) -> Result<Vec<Record>, DatabaseError> {
        match &self.target {
            Target::Connection(connection) => connection.clone()?.fetch(statement).await,
            Target::Transaction(connection, scope) => connection.fetch_in(scope, statement).await,
        }
    }

    /// Run a statement that writes and returns how many rows it changed.
    async fn execute(&self, statement: Statement) -> Result<u64, DatabaseError> {
        match &self.target {
            Target::Connection(connection) => connection.clone()?.execute(statement).await,
            Target::Transaction(connection, scope) => connection.execute_in(scope, statement).await,
        }
    }
}

/// Run each statement, in the transaction of the scope or the one of the task: the rows
/// that they return, or how many rows they changed when they return none.
async fn run_all(
    connection: crate::Connection,
    scope: Option<crate::transaction::Scope>,
    statements: Vec<Statement>,
    returning: bool,
) -> Result<(Vec<Record>, u64), DatabaseError> {
    let mut records = Vec::new();
    let mut changed = 0;

    for statement in statements {
        match (&scope, returning) {
            (Some(scope), true) => records.extend(connection.fetch_in(scope, statement).await?),
            (Some(scope), false) => changed += connection.execute_in(scope, statement).await?,
            (None, true) => records.extend(connection.fetch(statement).await?),
            (None, false) => changed += connection.execute(statement).await?,
        }
    }

    Ok((records, changed))
}

/// Run the lock, then the change of the row it locked, in the transaction of the task.
async fn locked(
    connection: crate::Connection,
    lock: Statement,
    change: impl FnOnce(Record) -> Result<Statement, DatabaseError>,
) -> Result<Option<Record>, DatabaseError> {
    let Some(row) = connection.fetch(lock).await?.into_iter().next() else {
        return Ok(None);
    };

    Ok(connection.fetch(change(row)?).await?.into_iter().next())
}

/// How many values an expression of `set()` binds.
fn values_of(expr: &Expr) -> usize {
    compile::values_of(expr)
}

/// The JSON of a column, or `{}` for `NULL` and a JSON `null`. The cast to `jsonb` lets a
/// `json` column change too.
fn document(column: &str) -> String {
    format!("coalesce(nullif({column}::jsonb, 'null'::jsonb), '{{}}'::jsonb)")
}

/// `coalesce("meta", '{}'::jsonb) || ?::jsonb`: the keys of the object replace theirs.
fn merged(column: &str, object: impl Serialize) -> Result<RawExpr, DatabaseError> {
    let quoted = name::column(column)?;
    let object = match serde_json::to_value(object) {
        Ok(object @ serde_json::Value::Object(_)) => object,
        _ => {
            return Err(DatabaseError::InvalidSql {
                reason: "`merge_json()` takes an object, as `json!({ \"plan\": \"pro\" })`".into(),
            });
        }
    };

    Ok(RawExpr {
        sql: RawSql::unchecked(format!("{} || ?::jsonb", document(&quoted))),
        values: vec![Value::Json(object)],
        unwritable: None,
    })
}

/// The JSON of the column with the number at the path added to: each object on the way is
/// made first, as `jsonb_set` does not make them, and then the number, where a missing
/// key is `0`.
fn added(
    path: &name::JsonPath,
    by: Value,
    subtract: bool,
    method: &str,
) -> Result<RawExpr, DatabaseError> {
    let keys = path
        .keys
        .iter()
        .map(|key| match key {
            JsonKey::Key(key) => Ok(Value::Text(key.clone())),
            JsonKey::Every => Err(DatabaseError::InvalidSql {
                reason: format!("`{method}()` changes one key: its path has no `*`"),
            }),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let column = &path.column;
    let mut changed = document(column);
    let mut values = Vec::new();

    for depth in 1..keys.len() {
        let parent = Value::List(keys[..depth].to_vec());

        changed = format!(
            "jsonb_set({changed}, ?, coalesce(nullif({column}::jsonb #> ?, 'null'::jsonb), '{{}}'::jsonb), true)"
        );
        values.push(parent.clone());
        values.push(parent);
    }

    let sign = if subtract { "-" } else { "+" };
    let target = Value::List(keys);

    values.extend([target.clone(), target, by]);

    Ok(RawExpr {
        sql: RawSql::unchecked(format!(
            "jsonb_set({changed}, ?, to_jsonb(coalesce(({column}::jsonb #>> ?)::numeric, 0) {sign} ?), true)"
        )),
        values,
        unwritable: None,
    })
}

/// One row of a write: a struct or a JSON object, and never a list.
fn one_row(row: impl Serialize, method: &str) -> Result<Row, DatabaseError> {
    match Shape::of(row)? {
        Shape::One(row) => Ok(row),
        // The list of `create()` goes to `create_many()`, as Node.
        Shape::Many(_) if method == "create" => Err(DatabaseError::WrongMethod {
            method: method.into(),
            instead: "create_many".into(),
        }),
        Shape::Many(_) | Shape::Other => Err(DatabaseError::InvalidSql {
            reason: format!("`{method}()` takes one row, as a struct or a JSON object"),
        }),
    }
}

/// The rows of `create_many()`: a list of structs or JSON objects.
fn many_rows(rows: impl Serialize) -> Result<Vec<Row>, DatabaseError> {
    match Shape::of(rows)? {
        Shape::Many(rows) => Ok(rows),
        Shape::One(_) => Err(DatabaseError::WrongMethod {
            method: "create_many".into(),
            instead: "create".into(),
        }),
        Shape::Other => Err(not_a_row("create_many")),
    }
}

fn not_a_row(method: &str) -> DatabaseError {
    DatabaseError::InvalidSql {
        reason: format!("`{method}()` takes rows as structs or JSON objects"),
    }
}

/// An `INSERT` of one row, from [`QueryBuilder::create()`]. Await it, or call
/// [`Create::set()`] first.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
/// use serde_json::json;
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let post = Database::table("posts")
///     .create(json!({ "title": "Hello" }))
///     .set("published_at", raw("now()"))
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a write does nothing until it is awaited"]
pub struct Create {
    builder: QueryBuilder,
    rows: Result<Row, DatabaseError>,
    sets: Vec<(String, Expr)>,
}

impl Create {
    /// Write the column with a value, an expression of `raw()` or a subquery, instead of the
    /// value of the row.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let user = Database::table("users")
    ///     .create(json!({ "name": "Ana" }))
    ///     .set("code", raw("upper(?)").bind("ana"))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn set(mut self, column: impl Into<String>, value: impl Into<Operand>) -> Self {
        let column = column.into();

        self.sets.retain(|(set, _)| *set != column);
        self.sets.push((column, value.into().0));
        self
    }

    /// The SQL of the `INSERT`, with `$1`, `$2` for its values, without running it.
    ///
    /// # Errors
    ///
    /// What is wrong with the write, as a name that is not a name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// let statement = Database::table("users").create(json!({ "name": "Ana" })).to_sql()?;
    ///
    /// assert_eq!(statement.sql(), r#"INSERT INTO "users" ("name") VALUES ($1) RETURNING *"#);
    /// # Ok::<(), DatabaseError>(())
    /// ```
    pub fn to_sql(&self) -> Result<Statement, DatabaseError> {
        let row = self.rows.clone()?;
        let sql = compile::insert(
            self.builder.checked()?,
            "create",
            &[row],
            &self.sets,
            &Conflict::Fail,
            true,
        )?;

        numbered(sql, self.builder.timeout)
    }
}

impl fmt::Debug for Create {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        written("Create", self.to_sql(), formatter)
    }
}

impl IntoFuture for Create {
    type Output = Result<Record, DatabaseError>;
    type IntoFuture = Pending<'static, Record>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let row = self.rows?;
            let sql = compile::insert(
                self.builder.checked()?,
                "create",
                &[row],
                &self.sets,
                &Conflict::Fail,
                true,
            )?;
            let connection = self.builder.connection_name();

            self.builder
                .write(self.builder.statement(sql))
                .await?
                .into_iter()
                .next()
                .ok_or(DatabaseError::NotFoundData { connection })
        })
    }
}

/// The `INSERT`s of many rows, from [`QueryBuilder::create_many()`]. Await it, or call
/// [`CreateMany::set()`] first.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
/// use serde_json::json;
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let tags = Database::table("tags")
///     .create_many(json!([{ "name": "rust" }, { "name": "sql" }]))
///     .set("created_at", raw("now()"))
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a write does nothing until it is awaited"]
pub struct CreateMany {
    builder: QueryBuilder,
    rows: Result<Vec<Row>, DatabaseError>,
    sets: Vec<(String, Expr)>,
}

impl CreateMany {
    /// Write the column of every row with a value, an expression of `raw()` or a subquery.
    /// See [`Create::set()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// Database::table("invites")
    ///     .create_many(json!([{ "email": "ana@example.com" }, { "email": "lima@example.com" }]))
    ///     .set("expires_at", raw("now() + interval '7 days'"))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn set(mut self, column: impl Into<String>, value: impl Into<Operand>) -> Self {
        let column = column.into();

        self.sets.retain(|(set, _)| *set != column);
        self.sets.push((column, value.into().0));
        self
    }
}

impl fmt::Debug for CreateMany {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CreateMany")
            .field("rows", &self.rows.as_ref().map(Vec::len))
            .finish_non_exhaustive()
    }
}

impl IntoFuture for CreateMany {
    type Output = Result<Vec<Record>, DatabaseError>;
    type IntoFuture = Pending<'static, Vec<Record>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let rows = self.rows?;
            let statements =
                self.builder
                    .batches("create_many", &rows, &self.sets, &Conflict::Fail, true)?;

            Ok(self.builder.in_order(statements, true).await?.0)
        })
    }
}

/// An `UPDATE`, from [`QueryBuilder::update()`]. Await it, or call [`Update::set()`] first.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
/// use serde_json::json;
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let changed = Database::table("users")
///     .filter(col("id").eq(7))
///     .update(json!({ "name": "Lima" }))
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a write does nothing until it is awaited"]
pub struct Update {
    builder: QueryBuilder,
    row: Result<Row, DatabaseError>,
    sets: Vec<(String, Expr)>,
    /// The columns that a change of their JSON writes.
    json: Vec<String>,
}

impl Update {
    /// Write the column with a value, an expression of `raw()`, another column or a
    /// subquery, instead of the value of the row.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// Database::table("posts")
    ///     .filter(col("id").eq(7))
    ///     .update(json!({ "title": "Hello" }))
    ///     .set("edited_at", raw("now()"))
    ///     .set("score", raw("score * ?").bind(2))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn set(mut self, column: impl Into<String>, value: impl Into<Operand>) -> Self {
        let column = column.into();

        // The value replaces a change of the JSON of the column.
        self.json.retain(|changed| *changed != column);
        self.sets.retain(|(set, _)| *set != column);
        self.sets.push((column, value.into().0));
        self
    }

    /// Merge the keys of the object into the JSON column, in the same `UPDATE`, as
    /// [`QueryBuilder::merge_json()`]. It replaces a value of the row or of `set()` for the
    /// column, and a later `set()` replaces it. A column changes once: a second change of
    /// its JSON makes the update fail with [`DatabaseError::InvalidSql`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let changed = Database::table("users")
    ///     .filter(col("id").eq(7))
    ///     .update(json!({ "name": "Lima" }))
    ///     .merge_json("meta", json!({ "plan": "pro" }))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn merge_json(self, column: impl Into<String>, object: impl Serialize) -> Self {
        let column = column.into();
        let change = merged(&column, object);

        self.json_change(column, "merge_json", change)
    }

    /// Add to the number at the JSON path, in the same `UPDATE`, as
    /// [`QueryBuilder::increment_json()`]. It replaces a value of the row or of `set()` for
    /// the column, as [`Update::merge_json()`] does, and changes a column once.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let seen = Database::table("posts")
    ///     .filter(col("id").eq(7))
    ///     .update(json!({ "seen": true }))
    ///     .increment_json("meta->views", 1)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn increment_json(self, path: impl AsRef<str>, by: impl Serialize) -> Self {
        self.json_add(path.as_ref(), by, false, "increment_json")
    }

    /// Subtract from the number at the JSON path, in the same `UPDATE`, as
    /// [`Update::increment_json()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let used = Database::table("plans")
    ///     .filter(col("id").eq(7))
    ///     .update(json!({ "used_at": "2026-12-31" }))
    ///     .decrement_json("meta->credits", 5)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn decrement_json(self, path: impl AsRef<str>, by: impl Serialize) -> Self {
        self.json_add(path.as_ref(), by, true, "decrement_json")
    }

    fn json_add(self, path: &str, by: impl Serialize, subtract: bool, method: &str) -> Self {
        let Some(parsed) = name::json_path(path) else {
            let change = Err(DatabaseError::InvalidSql {
                reason: format!("`{method}()` takes a JSON path, as `meta->views`"),
            });

            return self.json_change(path.to_string(), method, change);
        };
        let column = path
            .split_once("->")
            .map_or(path, |(column, _)| column)
            .trim();
        let change = parsed.and_then(|parsed| {
            let by = Value::from_serialize(by)?;

            compile::amount(&by, method)?;
            added(&parsed, by, subtract, method)
        });

        self.json_change(column.to_string(), method, change)
    }

    /// One change of the JSON of a column, which replaces its value in the row or in
    /// `set()`. PostgreSQL sets a column once in an `UPDATE`, so a second change of the
    /// same column is refused.
    fn json_change(
        mut self,
        column: String,
        method: &str,
        change: Result<RawExpr, DatabaseError>,
    ) -> Self {
        if self.json.contains(&column) {
            // The first mistake stays.
            if self.row.is_err() {
                return self;
            }

            self.row = Err(DatabaseError::InvalidSql {
                reason: format!(
                    "`{method}()` changes the JSON of `{column}` a second time: one change of each column in an `UPDATE`"
                ),
            });
            return self;
        }

        let expr = match change {
            Ok(raw) => Expr::Raw(raw),
            Err(error) => Expr::Failed(error),
        };

        self.json.push(column.clone());
        self.sets.retain(|(set, _)| *set != column);
        self.sets.push((column, expr));
        self
    }

    /// The SQL of the `UPDATE`, with `$1`, `$2` for its values, without running it.
    ///
    /// # Errors
    ///
    /// What is wrong with the write, as a query with a `limit()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// let statement = Database::table("users")
    ///     .filter(col("id").eq(7))
    ///     .update(json!({ "name": "Lima" }))
    ///     .to_sql()?;
    ///
    /// assert_eq!(
    ///     statement.sql(),
    ///     r#"UPDATE "users" SET "name" = $1 WHERE "id" = $2 RETURNING *"#
    /// );
    /// # Ok::<(), DatabaseError>(())
    /// ```
    pub fn to_sql(&self) -> Result<Statement, DatabaseError> {
        numbered(self.compile()?, self.builder.timeout)
    }

    fn compile(&self) -> Result<compile::Sql, DatabaseError> {
        let row = self.row.clone()?;
        let mut sets: Vec<(String, Expr)> = row
            .into_iter()
            .filter(|(column, _)| !self.sets.iter().any(|(set, _)| set == column))
            .map(|(column, value)| (column, Expr::Value(value)))
            .collect();

        sets.extend(self.sets.iter().cloned());
        compile::update(self.builder.checked()?, "update", &sets, Rows::Every)
    }
}

impl fmt::Debug for Update {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        written("Update", self.to_sql(), formatter)
    }
}

impl IntoFuture for Update {
    type Output = Result<Vec<Record>, DatabaseError>;
    type IntoFuture = Pending<'static, Vec<Record>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let sql = self.compile()?;

            self.builder.write(self.builder.statement(sql)).await
        })
    }
}

/// The statement of PostgreSQL for the SQL with `?`.
fn numbered(sql: compile::Sql, timeout: Option<Duration>) -> Result<Statement, DatabaseError> {
    let (text, values) = crate::sql::postgres(&sql.text, sql.values)?;

    Ok(Statement::new(text, values).limited(timeout))
}

/// The `Debug` of a write: its SQL and how many values, never the values.
fn written(
    name: &str,
    statement: Result<Statement, DatabaseError>,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    let mut debug = formatter.debug_struct(name);

    match statement {
        Ok(statement) => debug
            .field("sql", &statement.sql())
            .field("values", &statement.values().len()),
        Err(error) => debug.field("error", &error.to_string()),
    };

    debug.finish_non_exhaustive()
}

/// A row of a JSON object, for the tests of the generator.
#[cfg(test)]
pub(crate) fn tests_row(object: serde_json::Value) -> Row {
    match Shape::of(object) {
        Ok(Shape::One(row)) => row,
        _ => Row::new(),
    }
}
