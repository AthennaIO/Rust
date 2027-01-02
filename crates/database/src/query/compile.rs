//! The SQL of PostgreSQL for a [`Query`]. Each value is a `?`, which the driver numbers,
//! and each name passes through [`name`], as the keys of a JSON path that go in the SQL, so
//! nothing of a value is SQL, and a name is only a name.

use super::condition::{Aggregate, Cond, Expr, FullText, Function, Op, RawExpr, SearchMode};
use super::name::{JsonKey, JsonPath};
use super::write::Row;
use super::{
    Group, Join, Lock, Nulls, Order, OrderBy, Query, Selection, Source, Strength, Wait, name,
};
use crate::error::ordinal;
use crate::{DatabaseError, Value};

/// A text of SQL and its values, in the order of their `?`.
#[derive(Default)]
pub(crate) struct Sql {
    pub(crate) text: String,
    pub(crate) values: Vec<Value>,
    /// Inside `unaccent()`: each pattern compares without accents.
    unaccent: bool,
}

impl Sql {
    fn push(&mut self, text: &str) {
        self.text.push_str(text);
    }

    fn value(&mut self, value: Value) {
        self.values.push(value);
        self.text.push('?');
    }

    fn column(&mut self, column: &str) -> Result<(), DatabaseError> {
        let quoted = name::column(column)?;

        self.push(&quoted);
        Ok(())
    }

    /// A column that the query reads: a name, or a JSON path read as text,
    /// `"meta" #>> '{"plan"}'`.
    fn read(&mut self, column: &str) -> Result<(), DatabaseError> {
        match name::json_path(column) {
            None => self.column(column),
            Some(path) => {
                let path = path?;

                self.push(&path.column);
                self.push(" #>> ");
                self.keys(&path)
            }
        }
    }

    /// The keys of a path: in the SQL when they are plain, or else as one `text[]` value.
    fn keys(&mut self, path: &JsonPath) -> Result<(), DatabaseError> {
        match path.literal() {
            Some(literal) => self.push(&literal),
            None => self.value(keys(path)?),
        }

        Ok(())
    }

    fn raw(&mut self, raw: &RawExpr) -> Result<(), DatabaseError> {
        if let Some(position) = raw.unwritable {
            return Err(unwritable(self.values.len() + position));
        }

        let parsed = crate::sql::parse(raw.sql.as_str())?;

        // A text with `$1` keeps its own numbers, which cannot mix with the `?` of the query.
        if parsed.numbered.is_some() {
            return Err(DatabaseError::InvalidSql {
                reason: "a raw part of a query writes its values as `?`, not `$1`".into(),
            });
        }

        // Its text sits among the SQL of the query: a `)` of its own would end a group that
        // holds other conditions.
        if !parsed.balanced {
            return Err(DatabaseError::InvalidSql {
                reason:
                    "a raw part of a query closes a parenthesis it did not open, or leaves one open"
                        .into(),
            });
        }

        let placeholders = parsed
            .pieces
            .iter()
            .filter(|piece| !matches!(piece, crate::sql::Piece::Text(_)))
            .count();

        if placeholders != raw.values.len() {
            return Err(DatabaseError::WrongBindings {
                placeholders,
                values: raw.values.len(),
            });
        }

        self.push(raw.sql.as_str());

        // A `--` comment would hide the rest of the query.
        if parsed.line_comment {
            self.push("\n");
        }

        self.values.extend(raw.values.iter().cloned());
        Ok(())
    }
}

/// The `SELECT` of the query.
pub(crate) fn select(query: &Query) -> Result<Sql, DatabaseError> {
    let mut sql = Sql::default();

    select_into(&mut sql, query)?;
    Ok(sql)
}

fn select_into(sql: &mut Sql, query: &Query) -> Result<(), DatabaseError> {
    sql.push("SELECT ");
    selection(sql, &query.columns)?;
    sql.push(" FROM ");

    match &query.source {
        Some(Source::Table(table)) => sql.push(&name::aliased(table)?),
        Some(Source::Raw(raw)) => sql.raw(raw)?,
        None => {
            return Err(DatabaseError::InvalidSql {
                reason: "the query has no table: start it with `Database::table(..)`".into(),
            });
        }
    }

    joins(sql, &query.joins)?;
    conditions(sql, &query.conditions)?;
    groups(sql, &query.groups)?;
    clauses(sql, " HAVING ", &query.having)?;
    orders(sql, &query.orders)?;

    if let Some(limit) = query.limit {
        sql.push(" LIMIT ");
        sql.value(Value::UInt(limit));
    }

    if let Some(offset) = query.offset {
        sql.push(" OFFSET ");
        sql.value(Value::UInt(offset));
    }

    if let Some(lock) = &query.lock {
        locking(sql, lock)?;
    }

    Ok(())
}

/// ` FOR UPDATE OF "o" SKIP LOCKED`: after the limit, as PostgreSQL asks.
fn locking(sql: &mut Sql, lock: &Lock) -> Result<(), DatabaseError> {
    sql.push(match lock.strength {
        Strength::Update => " FOR UPDATE",
        Strength::NoKeyUpdate => " FOR NO KEY UPDATE",
        Strength::Share => " FOR SHARE",
    });

    for (index, table) in lock.tables.iter().enumerate() {
        sql.push(if index == 0 { " OF " } else { ", " });
        sql.push(&name::alias(table)?);
    }

    sql.push(match lock.wait {
        Wait::Block => "",
        Wait::Fail => " NOWAIT",
        Wait::Skip => " SKIP LOCKED",
    });

    Ok(())
}

/// The columns of a `SELECT` or a `RETURNING`: every one without a `select()`.
fn selection(sql: &mut Sql, columns: &[Selection]) -> Result<(), DatabaseError> {
    if columns.is_empty() {
        sql.push("*");
    }

    for (index, column) in columns.iter().enumerate() {
        if index > 0 {
            sql.push(", ");
        }

        match column {
            Selection::Column(column) if column.contains("->") => {
                return Err(DatabaseError::InvalidSql {
                    reason: format!(
                        "a JSON path in `select()` goes through `col()`, as `col(\"{}\").alias(..)`",
                        column.split_whitespace().next().unwrap_or_default()
                    ),
                });
            }
            Selection::Column(column) => sql.push(&name::aliased(column)?),
            Selection::Raw(raw) => sql.raw(raw)?,
            Selection::Expr { expr, alias } => {
                operand(sql, expr)?;

                if let Some(alias) = alias {
                    sql.push(" AS ");
                    sql.push(&name::alias(alias)?);
                }
            }
        }
    }

    Ok(())
}

/// The SQL of one column of `select()`, for its `Debug`.
pub(crate) fn selection_text(column: &Selection) -> String {
    let mut sql = Sql::default();

    match selection(&mut sql, std::slice::from_ref(column)) {
        Ok(()) => sql.text,
        Err(error) => format!("<{error}>"),
    }
}

/// The tables joined to the query.
fn joins(sql: &mut Sql, joins: &[Join]) -> Result<(), DatabaseError> {
    for join in joins {
        sql.push(" ");

        match join {
            Join::Table { kind, table, on } => {
                sql.push(kind.sql());
                sql.push(" ");
                sql.push(&name::aliased(table)?);

                if let Some(on) = on {
                    sql.push(" ON ");
                    grouped(sql, on, matches!(**on, Cond::Any(_)))?;
                }
            }
            Join::Raw(raw) => sql.raw(raw)?,
        }
    }

    Ok(())
}

/// ` GROUP BY ..`.
fn groups(sql: &mut Sql, groups: &[Group]) -> Result<(), DatabaseError> {
    for (index, group) in groups.iter().enumerate() {
        sql.push(if index == 0 { " GROUP BY " } else { ", " });

        match group {
            // Keys that go as a value have a `$n` that differs from the one of the same path
            // in the select, so PostgreSQL would not see them as the same group.
            Group::Column(column)
                if name::json_path(column)
                    .transpose()?
                    .is_some_and(|path| path.literal().is_none() && !path.every()) =>
            {
                return Err(DatabaseError::InvalidSql {
                    reason: format!(
                        "`group_by()` takes a JSON path whose keys are ASCII letters, digits, `_` and `-`, unlike `{column}`: select it with an alias and group by the alias, as `select([col(\"{column}\").alias(\"kind\")]).group_by([\"kind\"])`"
                    ),
                });
            }
            Group::Column(column) => sql.read(column)?,
            Group::Raw(raw) => sql.raw(raw)?,
        }
    }

    Ok(())
}

/// The name of the column that a subquery gives to its aggregate, unlikely to be a column of
/// the table.
const AGGREGATED: &str = "athenna_aggregate";

/// The `SELECT` of an aggregate over the rows of the query, in the column `aggregate`:
/// `count(*)` for `column` `*`. Without a limit, an offset or groups, the columns of
/// `select()` and the order go, as they change nothing. With them, the aggregate reads the
/// rows of the query as `find_many()` reads them, from a subquery, so an order or a group by
/// an alias of `select()` keeps its meaning; `count()` of a query with `group_by()` or
/// `having()` counts its groups. PostgreSQL locks rows, never an aggregate, so a query that
/// locks reads its rows from a subquery too, which locks them in the order of the query.
pub(crate) fn aggregate(
    query: &Query,
    method: &str,
    aggregate: Aggregate,
    column: &str,
) -> Result<Sql, DatabaseError> {
    let column = column.trim();
    let count_rows = column == "*" && aggregate == Aggregate::rows();
    let grouped = !query.groups.is_empty();

    // With a limit, the path goes into the subquery, where `operand()` would not see it.
    summable(aggregate.function, column)?;

    // Each group has its own sum: one number for all of them would be the first group's.
    if grouped && !count_rows {
        return Err(DatabaseError::InvalidSql {
            reason: format!(
                "`{method}()` can't aggregate a query with `group_by()`: select \
                 `col(..).{}()` and read each group with `find_many()`",
                aggregate.function.sql()
            ),
        });
    }

    let limited = query.limit.is_some() || query.offset.is_some();
    let locked = query.lock.is_some();
    // `having()` without `group_by()` makes one group of every row.
    let wrapped = limited || locked || (count_rows && (grouped || !query.having.is_empty()));
    let mut query = query.clone();
    let mut sql = Sql::default();
    // What reads the rows from a subquery, for the errors.
    let (with, without) = match (limited, locked) {
        (true, false) => ("`limit()` or `offset()`", "`limit()` and `offset()`"),
        (false, _) => ("a lock", "the lock"),
        (true, true) => (
            "`limit()`, `offset()` or a lock",
            "`limit()`, `offset()` and the lock",
        ),
    };

    if !wrapped {
        query.orders.clear();
        query.columns = vec![Selection::Expr {
            expr: Expr::Aggregate {
                aggregate,
                column: column.into(),
            },
            alias: Some("aggregate".into()),
        }];
        select_into(&mut sql, &query)?;

        return Ok(sql);
    }

    if count_rows {
        // The order changes no count, but it chooses the rows that a lock takes, and in
        // which order. Without columns, each row is a `1`.
        if !locked {
            query.orders.clear();
        }

        if query.columns.is_empty() {
            query.columns = vec![Selection::Raw(RawExpr::from("1"))];
        }
    } else {
        // Without `group_by()`, `having()` makes one group, whose rows have no column alone.
        if !query.having.is_empty() {
            return Err(DatabaseError::InvalidSql {
                reason: format!(
                    "`{method}()` of a query with `having()` reads every row: remove {without}"
                ),
            });
        }

        // A subquery names a column once: `users.*` would be many.
        if column == "*" || column.ends_with(".*") {
            return Err(DatabaseError::InvalidSql {
                reason: format!(
                    "`{method}()` with {with} reads one column: name it instead of `{column}`"
                ),
            });
        }

        query.columns.push(Selection::Expr {
            expr: Expr::Column(column.into()),
            alias: Some(AGGREGATED.into()),
        });
    }

    sql.push("SELECT ");
    operand(
        &mut sql,
        &Expr::Aggregate {
            aggregate,
            column: if count_rows { "*" } else { AGGREGATED }.into(),
        },
    )?;
    sql.push(r#" AS "aggregate" FROM ("#);
    select_into(&mut sql, &query)?;
    sql.push(r#") AS "rows""#);

    Ok(sql)
}

/// What an `INSERT` does when a row hits a unique index.
pub(crate) enum Conflict<'a> {
    /// The error of the database.
    Fail,
    /// `ON CONFLICT DO NOTHING`: the row is skipped.
    Ignore,
    /// `ON CONFLICT (..) DO UPDATE`: these columns take the values of the new row.
    Update {
        unique: &'a [String],
        update: &'a [String],
    },
}

/// An `INSERT` of rows into the table of the query. A column that a row lacks is
/// `DEFAULT`; `sets` go into every row.
pub(crate) fn insert(
    query: &Query,
    method: &str,
    rows: &[Row],
    sets: &[(String, Expr)],
    conflict: &Conflict<'_>,
    returning: bool,
) -> Result<Sql, DatabaseError> {
    let table = writable(query, method)?;
    let mut sql = Sql::default();
    let mut columns: Vec<&String> = Vec::new();

    // An `INSERT` has no row to read a column from.
    if sets
        .iter()
        .any(|(_, expr)| matches!(expr, Expr::Column(_) | Expr::Aggregate { .. }))
    {
        return Err(DatabaseError::InvalidSql {
            reason: format!("`{method}()` sets a value, `raw()` or a subquery, not a column"),
        });
    }

    for row in rows {
        for column in row.keys() {
            if !columns.contains(&column) && !sets.iter().any(|(set, _)| set == column) {
                columns.push(column);
            }
        }
    }

    // The same columns give the same text, so its plan is cached.
    columns.sort();

    sql.push("INSERT INTO ");
    sql.push(&name::aliased(table)?);

    if columns.is_empty() && sets.is_empty() {
        if rows.len() > 1 {
            return Err(DatabaseError::InvalidSql {
                reason: "rows without columns go one at a time".into(),
            });
        }

        sql.push(" DEFAULT VALUES");
    } else {
        sql.push(" (");

        let names = columns
            .iter()
            .map(|column| column.as_str())
            .chain(sets.iter().map(|(column, _)| column.as_str()));

        for (index, column) in names.enumerate() {
            if index > 0 {
                sql.push(", ");
            }

            sql.column(column)?;
        }

        sql.push(") VALUES ");

        for (index, row) in rows.iter().enumerate() {
            sql.push(if index == 0 { "(" } else { ", (" });

            for (index, column) in columns.iter().enumerate() {
                if index > 0 {
                    sql.push(", ");
                }

                match row.get(*column) {
                    Some(value) => sql.value(value.clone()),
                    None => sql.push("DEFAULT"),
                }
            }

            for (index, (_, expr)) in sets.iter().enumerate() {
                if index > 0 || !columns.is_empty() {
                    sql.push(", ");
                }

                operand(&mut sql, expr)?;
            }

            sql.push(")");
        }
    }

    match conflict {
        Conflict::Fail => {}
        Conflict::Ignore => sql.push(" ON CONFLICT DO NOTHING"),
        Conflict::Update { unique, update } => {
            sql.push(" ON CONFLICT (");

            for (index, column) in unique.iter().enumerate() {
                if index > 0 {
                    sql.push(", ");
                }

                sql.column(column)?;
            }

            sql.push(") DO ");

            if update.is_empty() {
                sql.push("NOTHING");
            }

            for (index, column) in update.iter().enumerate() {
                sql.push(if index == 0 { "UPDATE SET " } else { ", " });

                let quoted = name::column(column)?;

                sql.push(&format!("{quoted} = EXCLUDED.{quoted}"));
            }
        }
    }

    if returning {
        sql.push(" RETURNING ");
        selection(&mut sql, &query.columns)?;
    }

    Ok(sql)
}

/// How many values the `RETURNING` of a write binds, from `select_raw()`.
pub(crate) fn returning_values(query: &Query) -> Result<usize, DatabaseError> {
    let mut sql = Sql::default();

    selection(&mut sql, &query.columns)?;
    Ok(sql.values.len())
}

/// Which rows an `UPDATE` changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rows<'a> {
    /// Every row that matches.
    Every,
    /// The first row that matches, in the order of the query, locked until the change.
    First,
    /// The row of [`lock_first()`], by its `tableoid` and its `ctid`.
    At(&'a str, &'a str),
}

/// An `UPDATE` that returns the rows after the change, with the columns of `select()`
/// and in the order of `order_by()`.
pub(crate) fn update(
    query: &Query,
    method: &str,
    sets: &[(String, Expr)],
    rows: Rows<'_>,
) -> Result<Sql, DatabaseError> {
    let table = writable(query, method)?;
    let mut sql = Sql::default();
    let ordered = rows == Rows::Every && !query.orders.is_empty();
    let reference = name::reference(table)?;

    if sets.is_empty() {
        return Err(DatabaseError::InvalidSql {
            reason: format!("`{method}()` has no column to change"),
        });
    }

    // An `UPDATE` has no order: its rows come back through a `WITH` named as the table,
    // so `users.id` of `select()` and `order_by()` still finds them.
    if ordered {
        sql.push(&format!("WITH {reference} AS ("));
    }

    sql.push("UPDATE ");
    sql.push(&name::aliased(table)?);
    sets_of(&mut sql, sets)?;

    match rows {
        Rows::Every => conditions(&mut sql, &query.conditions)?,
        Rows::First => {
            // A `ctid` is unique in one table, and a partitioned table has many.
            sql.push(" WHERE (tableoid, ctid) = (SELECT tableoid, ctid FROM ");
            sql.push(&name::aliased(table)?);
            conditions(&mut sql, &query.conditions)?;
            orders(&mut sql, &query.orders)?;
            sql.push(" LIMIT 1 FOR UPDATE)");
        }
        // Sent as text: the driver has no type of its own for an `oid` or a `tid`.
        Rows::At(oid, ctid) => {
            sql.push(" WHERE tableoid = ");
            sql.value(Value::Text(oid.into()));
            sql.push("::text::oid AND ctid = ");
            sql.value(Value::Text(ctid.into()));
            sql.push("::text::tid");
        }
    }

    if ordered {
        sql.push(" RETURNING *) SELECT ");
        selection(&mut sql, &query.columns)?;
        sql.push(&format!(" FROM {reference}"));
        orders(&mut sql, &query.orders)?;
    } else {
        sql.push(" RETURNING ");
        selection(&mut sql, &query.columns)?;
    }

    Ok(sql)
}

/// Lock the first row that matches, in the order of the query, until the end of the
/// transaction: its `tableoid` and its `ctid`, for [`Rows::At`].
pub(crate) fn lock_first(query: &Query, method: &str) -> Result<Sql, DatabaseError> {
    let table = writable(query, method)?;
    let mut sql = Sql::default();

    sql.push("SELECT tableoid::text AS tableoid, ctid::text AS ctid FROM ");
    sql.push(&name::aliased(table)?);
    conditions(&mut sql, &query.conditions)?;
    orders(&mut sql, &query.orders)?;
    sql.push(" LIMIT 1 FOR UPDATE");

    Ok(sql)
}

/// An `UPDATE` that adds to a column, or subtracts from it, and returns nothing.
pub(crate) fn increment(
    query: &Query,
    method: &str,
    column: &str,
    by: Value,
    subtract: bool,
) -> Result<Sql, DatabaseError> {
    let table = writable(query, method)?;
    let mut sql = Sql::default();

    amount(&by, method)?;

    let quoted = name::column(column)?;

    sql.push("UPDATE ");
    sql.push(&name::aliased(table)?);
    sql.push(&format!(
        " SET {quoted} = {quoted} {} ",
        if subtract { "-" } else { "+" }
    ));
    sql.value(by);
    conditions(&mut sql, &query.conditions)?;

    Ok(sql)
}

/// A `DELETE` of the rows that match.
pub(crate) fn delete(query: &Query) -> Result<Sql, DatabaseError> {
    let table = writable(query, "delete")?;
    let mut sql = Sql::default();

    if !query.orders.is_empty() {
        return Err(DatabaseError::InvalidSql {
            reason: "`delete()` takes no `order_by()`: PostgreSQL deletes every row that matches"
                .into(),
        });
    }

    sql.push("DELETE FROM ");
    sql.push(&name::aliased(table)?);
    conditions(&mut sql, &query.conditions)?;

    Ok(sql)
}

/// ` SET "a" = ?, ..`.
fn sets_of(sql: &mut Sql, sets: &[(String, Expr)]) -> Result<(), DatabaseError> {
    for (index, (column, expr)) in sets.iter().enumerate() {
        sql.push(if index == 0 { " SET " } else { ", " });
        sql.column(column)?;
        sql.push(" = ");
        operand(sql, expr)?;
    }

    Ok(())
}

/// The table that a write changes. A write never takes a `limit()` or an `offset()`:
/// PostgreSQL has none in an `UPDATE` or a `DELETE`, and ignoring them would change more
/// rows than asked.
pub(crate) fn writable<'a>(query: &'a Query, method: &str) -> Result<&'a str, DatabaseError> {
    if !query.joins.is_empty() || !query.groups.is_empty() || !query.having.is_empty() {
        return Err(DatabaseError::InvalidSql {
            reason: format!(
                "`{method}()` writes to one table, without `join()`, `group_by()` or `having()`: filter by a subquery, as `col(\"id\").is_in(..)`"
            ),
        });
    }

    // The rows of a write come back one by one: an aggregate has no row of its own.
    if query.columns.iter().any(|column| {
        matches!(
            column,
            Selection::Expr {
                expr: Expr::Aggregate { .. },
                ..
            }
        )
    }) {
        return Err(DatabaseError::InvalidSql {
            reason: format!("`{method}()` returns its rows: select columns, not aggregates"),
        });
    }

    if query.limit.is_some() || query.offset.is_some() {
        return Err(DatabaseError::InvalidSql {
            reason: format!(
                "`{method}()` takes no `limit()` or `offset()`: filter by a subquery, as `col(\"id\").is_in(..)`"
            ),
        });
    }

    // A lock that skips rows, or does not wait, would be lost: the write waits for them.
    if query.lock.is_some() {
        let reason = match method.starts_with("create") || method == "upsert" {
            true => format!(
                "`{method}()` takes no lock: remove `for_update()` and the other lock methods of the query"
            ),
            false => format!(
                "`{method}()` locks the rows it changes already: to skip locked rows, or not to wait for them, filter by a subquery that locks, as `col(\"id\").eq(..)`"
            ),
        };

        return Err(DatabaseError::InvalidSql { reason });
    }

    match &query.source {
        Some(Source::Table(table)) => Ok(table),
        _ => Err(DatabaseError::InvalidSql {
            reason: format!(
                "`{method}()` writes to a table: start the query with `Database::table(..)`"
            ),
        }),
    }
}

/// ` WHERE ..`, each `filter` in its own group.
fn conditions(sql: &mut Sql, conditions: &[Cond]) -> Result<(), DatabaseError> {
    clauses(sql, " WHERE ", conditions)
}

/// ` WHERE ..` or ` HAVING ..`, each call in its own group.
fn clauses(sql: &mut Sql, keyword: &str, conditions: &[Cond]) -> Result<(), DatabaseError> {
    for (index, cond) in conditions.iter().enumerate() {
        sql.push(if index == 0 { keyword } else { " AND " });
        grouped(sql, cond, matches!(cond, Cond::Any(_)))?;
    }

    Ok(())
}

fn orders(sql: &mut Sql, orders: &[Order]) -> Result<(), DatabaseError> {
    for (index, order) in orders.iter().enumerate() {
        sql.push(if index == 0 { " ORDER BY " } else { ", " });

        match &order.by {
            OrderBy::Column(column) => {
                sql.read(column)?;
                sql.push(if order.descending { " DESC" } else { " ASC" });
            }
            OrderBy::Raw(raw) => sql.raw(raw)?,
            // The most relevant first, as the only order that a search has.
            OrderBy::FullText(search) => {
                full_text(sql, search, true)?;
                sql.push(" DESC");
            }
        }

        match order.nulls {
            Some(Nulls::First) => sql.push(" NULLS FIRST"),
            Some(Nulls::Last) => sql.push(" NULLS LAST"),
            None => {}
        }
    }

    Ok(())
}

fn grouped(sql: &mut Sql, cond: &Cond, parentheses: bool) -> Result<(), DatabaseError> {
    if parentheses {
        sql.push("(");
    }

    condition(sql, cond)?;

    if parentheses {
        sql.push(")");
    }

    Ok(())
}

pub(crate) fn condition(sql: &mut Sql, cond: &Cond) -> Result<(), DatabaseError> {
    if sql.unaccent
        && !matches!(
            cond,
            Cond::All(_) | Cond::Any(_) | Cond::Not(_) | Cond::Compare { .. } | Cond::Unaccent(_)
        )
    {
        return Err(unaccent_error());
    }

    match cond {
        // `db::all([])` of Laravel matches every row, and `db::any([])` none.
        Cond::All(all) if all.is_empty() => sql.push("TRUE"),
        Cond::Any(any) if any.is_empty() => sql.push("FALSE"),
        Cond::All(all) => {
            for (index, cond) in all.iter().enumerate() {
                if index > 0 {
                    sql.push(" AND ");
                }

                grouped(sql, cond, matches!(cond, Cond::Any(_)))?;
            }
        }
        Cond::Any(any) => {
            for (index, cond) in any.iter().enumerate() {
                if index > 0 {
                    sql.push(" OR ");
                }

                grouped(sql, cond, matches!(cond, Cond::All(_)))?;
            }
        }
        Cond::Not(cond) => {
            sql.push("NOT ");
            grouped(sql, cond, true)?;
        }
        Cond::Compare { left, op, right } => compare(sql, left, *op, right)?,
        Cond::Null { expr, not } => {
            operand(sql, expr)?;
            sql.push(if *not { " IS NOT NULL" } else { " IS NULL" });
        }
        Cond::In { expr, list, not } => {
            let path = json_of(expr)?;

            match (&path, list) {
                (Some(path), _) if path.every() => return Err(every_error("is_in")),
                // Numbers, `bool`s and JSON compare as JSON; a text as text.
                (Some(path), Expr::Value(Value::List(items)))
                    if !items.is_empty() && items.iter().all(is_json) =>
                {
                    json_read(sql, path, None)?;
                }
                _ => operand(sql, expr)?,
            }

            match list {
                // A list of `u8` is written as bytes, and PostgreSQL reads them as numbers.
                Expr::Value(Value::List(_) | Value::Bytes(_)) => {
                    // One array for any size: one plan, and no limit of values.
                    sql.push(if *not { " <> ALL(" } else { " = ANY(" });
                    operand(sql, list)?;
                    sql.push(")");
                }
                Expr::Query(_) | Expr::Failed(_) | Expr::Raw(_) => {
                    sql.push(if *not { " NOT IN " } else { " IN " });
                    operand(sql, list)?;
                }
                Expr::Unwritable => operand(sql, list)?,
                _ => {
                    return Err(DatabaseError::InvalidSql {
                        reason: "`is_in()` and `is_not_in()` take a list or a query".into(),
                    });
                }
            }
        }
        Cond::Between {
            expr,
            low,
            high,
            not,
        } => {
            if [low, high]
                .iter()
                .any(|end| matches!(end, Expr::Value(Value::Null)))
            {
                return Err(null_comparison());
            }

            match json_of(expr)? {
                Some(path) if path.every() => return Err(every_error("between")),
                // Both ends of the same type, as the ends of `lt()` and `gt()`.
                Some(path) if [low, high].iter().all(|end| json_operand(end)) => {
                    let kind = json_kind(low);

                    if kind != json_kind(high) {
                        return Err(DatabaseError::InvalidSql {
                            reason: "`between()` of a JSON path takes two ends of the same type, as two numbers".into(),
                        });
                    }

                    json_read(sql, &path, kind)?;
                }
                _ => operand(sql, expr)?,
            }

            sql.push(if *not { " NOT BETWEEN " } else { " BETWEEN " });
            operand(sql, low)?;
            sql.push(" AND ");
            operand(sql, high)?;
        }
        Cond::Exists { query, not } => {
            sql.push(if *not { "NOT EXISTS " } else { "EXISTS " });
            operand(sql, query)?;
        }
        Cond::Raw(raw) => {
            sql.push("(");
            sql.raw(raw)?;
            sql.push(")");
        }
        Cond::FullText(search) => full_text(sql, search, false)?,
        Cond::Unaccent(cond) => {
            let outer = std::mem::replace(&mut sql.unaccent, true);
            // A group keeps its parentheses, as `a AND (b OR c)` of `search()`.
            let written = grouped(sql, cond, matches!(**cond, Cond::All(_) | Cond::Any(_)));

            sql.unaccent = outer;
            written?;
        }
        Cond::Rows { left, op, right } => {
            row(sql, left)?;
            sql.push(operator(*op));
            row(sql, right)?;
        }
    }

    Ok(())
}

/// A list of operands in parentheses, as `(created_at, id)`.
fn row(sql: &mut Sql, exprs: &[Expr]) -> Result<(), DatabaseError> {
    sql.push("(");

    for (index, expr) in exprs.iter().enumerate() {
        if index > 0 {
            sql.push(", ");
        }

        operand(sql, expr)?;
    }

    sql.push(")");
    Ok(())
}

/// The SQL of an operator, with its spaces.
fn operator(op: Op) -> &'static str {
    match op {
        Op::Eq => " = ",
        Op::Ne => " <> ",
        Op::Lt => " < ",
        Op::Le => " <= ",
        Op::Gt => " > ",
        Op::Ge => " >= ",
        Op::Like => " LIKE ",
        Op::ILike => " ILIKE ",
    }
}

fn compare(sql: &mut Sql, left: &Expr, op: Op, right: &Expr) -> Result<(), DatabaseError> {
    if sql.unaccent {
        if !matches!(op, Op::Like | Op::ILike) {
            return Err(unaccent_error());
        }

        sql.push("unaccent(");
        operand(sql, left)?;
        sql.push(if op == Op::Like {
            ") LIKE "
        } else {
            ") ILIKE "
        });

        return match right {
            Expr::Value(Value::Null) => Err(null_comparison()),
            Expr::Value(Value::Text(pattern)) => {
                unaccented(sql, pattern);
                Ok(())
            }
            right => {
                sql.push("unaccent(");
                operand(sql, right)?;
                sql.push(")");
                Ok(())
            }
        };
    }

    match json_of(left)? {
        Some(path) if path.every() => return every(sql, &path, op, right),
        // A number, a `bool` or JSON compares as JSON, as Laravel for Rust: `20` is not
        // the text `"20"`, and a text never breaks the query as a cast would. An order
        // compares values of the same type only.
        Some(path) if json_operand(right) && !matches!(op, Op::Like | Op::ILike) => {
            let ordered = matches!(op, Op::Lt | Op::Le | Op::Gt | Op::Ge);

            json_read(sql, &path, json_kind(right).filter(|_| ordered))?;
        }
        _ => operand(sql, left)?,
    }

    // `= NULL` is never true in SQL; a `None` means the column has no value.
    if matches!(right, Expr::Value(Value::Null)) {
        match op {
            Op::Eq => {
                sql.push(" IS NULL");
                return Ok(());
            }
            Op::Ne => {
                sql.push(" IS NOT NULL");
                return Ok(());
            }
            _ => return Err(null_comparison()),
        }
    }

    sql.push(operator(op));

    operand(sql, right)
}

fn operand(sql: &mut Sql, expr: &Expr) -> Result<(), DatabaseError> {
    match expr {
        Expr::Column(column) => sql.read(column),
        Expr::Relevance(search) => full_text(sql, search, true),
        Expr::Aggregate { aggregate, column } => {
            // `sum(*)` is no SQL, and `count(DISTINCT *)` neither.
            let star = column.trim() == "*" || column.trim().ends_with(".*");

            if star && *aggregate != Aggregate::rows() {
                return Err(DatabaseError::InvalidSql {
                    reason: "only `count()` reads every row with `*`: name a column".into(),
                });
            }

            summable(aggregate.function, column)?;

            sql.push(aggregate.function.sql());
            sql.push(if aggregate.distinct {
                "(DISTINCT "
            } else {
                "("
            });
            sql.read(column)?;
            sql.push(")");
            Ok(())
        }
        Expr::Value(value) => {
            sql.value(value.clone());
            Ok(())
        }
        Expr::Unwritable => Err(unwritable(sql.values.len() + 1)),
        Expr::Query(query) => {
            // `unaccent()` changes the patterns of its condition, not those of a subquery.
            let outer = std::mem::replace(&mut sql.unaccent, false);

            sql.push("(");

            let written = select_into(sql, query);

            sql.unaccent = outer;
            written?;
            sql.push(")");
            Ok(())
        }
        Expr::Failed(error) => Err(error.clone()),
        Expr::Raw(raw) => {
            sql.push("(");
            sql.raw(raw)?;
            sql.push(")");
            Ok(())
        }
    }
}

/// A path of JSON reads text, which PostgreSQL neither sums nor averages.
fn summable(function: Function, column: &str) -> Result<(), DatabaseError> {
    if matches!(function, Function::Sum | Function::Avg) && name::json_path(column).is_some() {
        return Err(DatabaseError::InvalidSql {
            reason: format!(
                "`{}()` of the JSON path `{column}` would read text: cast it in `select_raw()`, as `sum((meta->>'total')::numeric)`",
                function.sql()
            ),
        });
    }

    Ok(())
}

/// The JSON path of a column, when it has one.
fn json_of(expr: &Expr) -> Result<Option<JsonPath>, DatabaseError> {
    match expr {
        Expr::Column(column) => name::json_path(column).transpose(),
        _ => Ok(None),
    }
}

/// Whether a value compares as JSON: anything but a text, `NULL` and bytes.
fn is_json(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Text(_) | Value::Bytes(_))
}

fn json_operand(expr: &Expr) -> bool {
    matches!(expr, Expr::Value(value) if is_json(value))
}

/// The keys of a path as one `text[]` value.
fn keys(path: &JsonPath) -> Result<Value, DatabaseError> {
    path.keys
        .iter()
        .map(|key| match key {
            JsonKey::Key(key) => Ok(Value::Text(key.clone())),
            JsonKey::Every => Err(every_error("read")),
        })
        .collect::<Result<_, _>>()
        .map(Value::List)
}

/// The JSON at a path without `*`, where a JSON `null` is `NULL` as a missing key is. With
/// a type, as `number`, a value of another type is `NULL` too: PostgreSQL orders JSON by its
/// type first, so without it `lt(18)` would match a text, and `gt(18)` a `bool`.
fn json_read(sql: &mut Sql, path: &JsonPath, kind: Option<&str>) -> Result<(), DatabaseError> {
    let json = |sql: &mut Sql| {
        sql.push(&path.column);
        sql.push("::jsonb #> ");
        sql.keys(path)
    };

    match kind {
        None => {
            sql.push("nullif(");
            json(sql)?;
            sql.push(", 'null'::jsonb)");
        }
        Some(kind) => {
            sql.push("CASE WHEN jsonb_typeof(");
            json(sql)?;
            sql.push(&format!(") = '{kind}' THEN "));
            json(sql)?;
            sql.push(" END");
        }
    }

    Ok(())
}

/// The type of JSON of a value that compares as JSON, as `jsonb_typeof` names it.
fn json_kind(expr: &Expr) -> Option<&'static str> {
    match expr {
        Expr::Value(Value::Bool(_)) => Some("boolean"),
        Expr::Value(Value::Int(_) | Value::UInt(_) | Value::Float(_)) => Some("number"),
        Expr::Value(Value::List(_)) => Some("array"),
        // `serde` writes a map or a struct as `Json`, and anything else as another value.
        Expr::Value(Value::Json(_)) => Some("object"),
        _ => None,
    }
}

/// A comparison of every item of a path with `*`: whether one of them matches, with the
/// path and the value as values of `jsonb_path_exists`.
fn every(sql: &mut Sql, path: &JsonPath, op: Op, right: &Expr) -> Result<(), DatabaseError> {
    let operator = match op {
        Op::Eq => "==",
        Op::Ne => "!=",
        Op::Lt => "<",
        Op::Le => "<=",
        Op::Gt => ">",
        Op::Ge => ">=",
        Op::Like | Op::ILike => return Err(every_error("like")),
    };
    let value = match right {
        Expr::Value(Value::Null) => return Err(every_error("is_null")),
        Expr::Value(value) => value.to_json().ok_or_else(|| DatabaseError::InvalidSql {
            reason: "a path with `*` compares with a value that is JSON, not `NaN` or bytes".into(),
        })?,
        _ => return Err(every_error("compare")),
    };
    let mut jsonpath = String::from("$");

    for key in &path.keys {
        match key {
            JsonKey::Every => jsonpath.push_str("[*]"),
            JsonKey::Key(index) if index.bytes().all(|byte| byte.is_ascii_digit()) => {
                jsonpath.push_str(&format!("[{index}]"));
            }
            JsonKey::Key(key) => {
                let escaped = key.replace('\\', "\\\\").replace('"', "\\\"");

                jsonpath.push_str(&format!(".\"{escaped}\""));
            }
        }
    }

    jsonpath.push_str(&format!(" ? (@ {operator} $value)"));

    sql.push("jsonb_path_exists(");
    sql.push(&path.column);
    sql.push("::jsonb, (");
    sql.value(Value::Text(jsonpath));
    sql.push("::text)::jsonpath, ");
    sql.value(Value::Json(serde_json::json!({ "value": value })));
    sql.push(")");
    Ok(())
}

/// The pattern of a `like()` under `unaccent()`. `unaccent` turns some letters into `\`, `%`
/// or `_`, as `％` into `%`, which would be a wildcard: so a text with a `%` at its start or
/// end, as `contains()` writes it, is escaped after `unaccent`, in the SQL. Another pattern
/// goes as it is.
fn unaccented(sql: &mut Sql, pattern: &str) {
    let Some((starts, text, ends)) = literal(pattern) else {
        sql.push("unaccent(");
        sql.value(Value::Text(pattern.into()));
        sql.push(")");
        return;
    };

    sql.push("(");

    if starts {
        sql.push("'%' || ");
    }

    sql.push("replace(replace(replace(unaccent(");
    sql.value(Value::Text(text));
    sql.push(r"), E'\\', E'\\\\'), '%', E'\\%'), '_', E'\\_')");

    if ends {
        sql.push(" || '%'");
    }

    sql.push(")");
}

/// A pattern as `%text%`, `text%`, `%text` or `text`, whose text has no wildcard: whether it
/// starts and ends with `%`, and the text without its escapes.
fn literal(pattern: &str) -> Option<(bool, String, bool)> {
    let (starts, rest) = match pattern.strip_prefix('%') {
        Some(rest) => (true, rest),
        None => (false, pattern),
    };
    let mut text = String::new();
    let mut ends = false;
    let mut chars = rest.chars();

    while let Some(char) = chars.next() {
        match char {
            '\\' => text.push(chars.next()?),
            '%' if chars.as_str().is_empty() => ends = true,
            '%' | '_' => return None,
            char => text.push(char),
        }
    }

    Some((starts, text, ends))
}

fn every_error(method: &str) -> DatabaseError {
    DatabaseError::InvalidSql {
        reason: format!(
            "a JSON path with `*` only compares with a value, with `eq()`, `ne()`, `lt()`, `le()`, `gt()` or `ge()`, not in `{method}`"
        ),
    }
}

fn unaccent_error() -> DatabaseError {
    DatabaseError::InvalidSql {
        reason: "`unaccent()` changes a `like()`, `ilike()`, `starts_with()`, `ends_with()` or `contains()`".into(),
    }
}

/// A full-text search: `to_tsvector` of each column, joined, `@@` the query of its text;
/// or, as `relevance`, its `ts_rank`. The language is a name, written in the SQL, since an
/// index on `to_tsvector('english', ..)` is used only with the same constant.
fn full_text(sql: &mut Sql, search: &FullText, relevance: bool) -> Result<(), DatabaseError> {
    if search.columns.is_empty() {
        return Err(DatabaseError::InvalidSql {
            reason: "`full_text()` searches at least one column".into(),
        });
    }

    let language = search.language.as_deref().unwrap_or("english");
    let mut chars = language.chars();
    let named = chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|char| char.is_ascii_alphanumeric() || char == '_')
        && language.len() <= 63;

    if !named {
        return Err(DatabaseError::InvalidSql {
            reason: format!(
                "`{}` is not the name of a text search configuration, as `english` or `portuguese`",
                language.chars().take(60).collect::<String>()
            ),
        });
    }

    let function = match search.mode {
        SearchMode::Plain => "plainto_tsquery",
        SearchMode::Phrase => "phraseto_tsquery",
        SearchMode::Websearch => "websearch_to_tsquery",
    };

    sql.push(if relevance { "ts_rank(" } else { "(" });

    for (index, column) in search.columns.iter().enumerate() {
        if index > 0 {
            sql.push(" || ");
        }

        // A `NULL` column would make the whole vector `NULL`.
        sql.push(&format!("to_tsvector('{language}', coalesce("));
        sql.read(column)?;
        sql.push(", ''))");
    }

    sql.push(if relevance { ", " } else { ") @@ " });
    sql.push(&format!("{function}('{language}', "));
    sql.value(Value::Text(search.text.clone()));
    sql.push(if relevance { "))" } else { ")" });
    Ok(())
}

/// How many values an expression binds, as a path of JSON or a subquery.
pub(crate) fn values_of(expr: &Expr) -> usize {
    match expr {
        Expr::Value(_) | Expr::Unwritable => 1,
        expr => {
            let mut sql = Sql::default();

            operand(&mut sql, expr).map_or(0, |()| sql.values.len())
        }
    }
}

/// The amount of an increment: a `NULL` would make the column `NULL`.
pub(crate) fn amount(by: &Value, method: &str) -> Result<(), DatabaseError> {
    if by.is_null() {
        return Err(DatabaseError::InvalidSql {
            reason: format!("`{method}()` takes a number, not `None`"),
        });
    }

    Ok(())
}

/// A `None` compared by order or by pattern, which no row would match.
fn null_comparison() -> DatabaseError {
    DatabaseError::InvalidSql {
        reason:
            "only `eq()` and `ne()` compare with `None`: use `when_some()` to skip a missing value"
                .into(),
    }
}

fn unwritable(position: usize) -> DatabaseError {
    DatabaseError::InvalidValue {
        position: ordinal(position),
        expected: "value that serde writes".into(),
    }
}

/// The text of a condition, for its `Debug`.
pub(crate) fn condition_text(cond: &Cond) -> String {
    let mut sql = Sql::default();

    match condition(&mut sql, cond) {
        Ok(()) => sql.text,
        Err(error) => format!("<{error}>"),
    }
}
