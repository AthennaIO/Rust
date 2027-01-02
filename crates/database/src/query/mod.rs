//! The query builder: `Database::table("users").filter(..).find_many()`.

mod aggregate;
mod compile;
mod condition;
mod name;
mod paginate;
mod write;

use std::fmt;
use std::future::Future;
use std::panic::Location;
use std::time::Duration;

use serde::de::DeserializeOwned;

pub use condition::{
    Column, Condition, FullText, Operand, RawExpr, Relevance, Selected, col, exists, full_text, raw,
};
pub(crate) use paginate::lazy;
pub use paginate::{CursorPaginate, Paginate};
pub use write::{Create, CreateMany, Update};

use crate::raw::Target;
use crate::{DatabaseError, Record, Statement};
use condition::{Cond, Expr};

/// A query of a table, built a method at a time and run by a method that reads, as
/// [`QueryBuilder::find_many()`]. Nothing reaches the database before that, so a query may
/// be kept, passed to a function and cloned.
///
/// Start one with `Database::table()`, `Database::connection(..)?.table()`, or
/// `trx.table()` inside a transaction. Rows are [`Record`]s; each read has an `_as` form
/// that decodes them into a struct that implements `Deserialize`.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let users = Database::table("users")
///     .select(["id", "name"])
///     .filter(col("active").eq(true) & col("age").ge(18))
///     .order_by("name")
///     .limit(20)
///     .find_many()
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a query does nothing until it runs, as with `find_many()`"]
#[derive(Clone)]
pub struct QueryBuilder {
    target: Target,
    query: Query,
    place: &'static Location<'static>,
    primary: bool,
    /// The first mistake of the building, returned when the query runs.
    error: Option<DatabaseError>,
    /// What the last `search()` left, for an `unaccent()` right after it.
    searched: Option<Searched>,
    /// Its statement runs in a savepoint of a transaction, as a page of a cursor of a client.
    guarded: bool,
    /// The most time that the database may take to run each statement.
    timeout: Option<Duration>,
}

/// What `search()` did to the conditions.
#[derive(Clone, Copy)]
enum Searched {
    /// Its condition is the last one.
    Added(usize),
    /// An empty text added nothing, when there were this many conditions.
    Nothing(usize),
}

/// What the query asks, for the generator of each database.
#[derive(Clone, Default)]
pub(crate) struct Query {
    pub(crate) source: Option<Source>,
    pub(crate) columns: Vec<Selection>,
    pub(crate) joins: Vec<Join>,
    pub(crate) conditions: Vec<Cond>,
    pub(crate) groups: Vec<Group>,
    pub(crate) having: Vec<Cond>,
    pub(crate) orders: Vec<Order>,
    pub(crate) limit: Option<u64>,
    pub(crate) offset: Option<u64>,
    pub(crate) lock: Option<Lock>,
}

/// How the query locks the rows it reads, until the end of its transaction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Lock {
    pub(crate) strength: Strength,
    pub(crate) wait: Wait,
    /// The tables whose rows it locks, by their alias: empty for every table.
    pub(crate) tables: Vec<String>,
}

/// What the lock keeps other transactions from doing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Strength {
    /// `FOR UPDATE`: writing, deleting or locking the rows.
    #[default]
    Update,
    /// `FOR NO KEY UPDATE`: the same, but a row of another table may still point to them.
    NoKeyUpdate,
    /// `FOR SHARE`: writing or deleting the rows.
    Share,
}

/// What the query does with a row that another transaction locked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Wait {
    /// Wait until the other transaction ends.
    #[default]
    Block,
    /// `NOWAIT`: fail at once.
    Fail,
    /// `SKIP LOCKED`: leave the row out.
    Skip,
}

#[derive(Clone)]
pub(crate) enum Source {
    Table(String),
    Raw(RawExpr),
}

#[derive(Clone)]
pub(crate) enum Selection {
    Column(String),
    Raw(RawExpr),
    /// A column or its aggregate, with an alias or none.
    Expr {
        expr: Expr,
        alias: Option<String>,
    },
}

/// A table joined to the query.
#[derive(Clone)]
pub(crate) enum Join {
    Table {
        kind: JoinKind,
        table: String,
        on: Option<Box<Cond>>,
    },
    Raw(RawExpr),
}

/// The kinds of `JOIN`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JoinKind {
    Inner,
    Left,
    Right,
    LeftOuter,
    RightOuter,
    FullOuter,
    Cross,
}

impl JoinKind {
    pub(crate) fn sql(self) -> &'static str {
        match self {
            Self::Inner => "INNER JOIN",
            Self::Left => "LEFT JOIN",
            Self::Right => "RIGHT JOIN",
            Self::LeftOuter => "LEFT OUTER JOIN",
            Self::RightOuter => "RIGHT OUTER JOIN",
            Self::FullOuter => "FULL OUTER JOIN",
            Self::Cross => "CROSS JOIN",
        }
    }
}

/// A part of `GROUP BY`.
#[derive(Clone)]
pub(crate) enum Group {
    Column(String),
    Raw(RawExpr),
}

#[derive(Clone)]
pub(crate) struct Order {
    pub(crate) by: OrderBy,
    pub(crate) descending: bool,
    pub(crate) nulls: Option<Nulls>,
}

#[derive(Clone)]
pub(crate) enum OrderBy {
    Column(String),
    Raw(RawExpr),
    FullText(Box<FullText>),
}

/// What `order_by()` sorts by: a name, as `"name"` or `"meta->title"`, or a
/// [`full_text()`] search, the most relevant rows first. Methods take `impl Into<Ordered>`,
/// so it is never written by hand.
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
/// use athenna_database::Ordered;
///
/// let by_name: Ordered = "name".into();
/// let by_relevance: Ordered = full_text(["title"], "rust").into();
/// ```
#[derive(Clone)]
pub struct Ordered(OrderBy);

impl From<&str> for Ordered {
    fn from(column: &str) -> Self {
        Self(OrderBy::Column(column.into()))
    }
}

impl From<String> for Ordered {
    fn from(column: String) -> Self {
        Self(OrderBy::Column(column))
    }
}

impl From<&String> for Ordered {
    fn from(column: &String) -> Self {
        Self(OrderBy::Column(column.clone()))
    }
}

impl From<FullText> for Ordered {
    fn from(search: FullText) -> Self {
        Self(OrderBy::FullText(Box::new(search)))
    }
}

impl fmt::Debug for Ordered {
    /// The column or the search, never the text of a search.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            OrderBy::Column(column) => formatter.debug_tuple("Ordered").field(column).finish(),
            OrderBy::Raw(raw) => formatter.debug_tuple("Ordered").field(raw).finish(),
            OrderBy::FullText(search) => formatter.debug_tuple("Ordered").field(search).finish(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Nulls {
    First,
    Last,
}

impl fmt::Debug for QueryBuilder {
    /// The SQL with `?` for each value, and how many values; never the values.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = formatter.debug_struct("QueryBuilder");

        match self.compile() {
            Ok(sql) => debug
                .field("sql", &sql.text)
                .field("values", &sql.values.len()),
            Err(error) => debug.field("error", &error.to_string()),
        };

        debug.finish_non_exhaustive()
    }
}

impl QueryBuilder {
    pub(crate) fn new(target: Target, table: String, place: &'static Location<'static>) -> Self {
        Self {
            target,
            query: Query {
                source: Some(Source::Table(table)),
                ..Query::default()
            },
            place,
            primary: false,
            error: None,
            searched: None,
            guarded: false,
            timeout: None,
        }
    }

    /// Keep the first mistake, which the query returns when it runs.
    fn fail(mut self, reason: &str) -> Self {
        self.error.get_or_insert(DatabaseError::InvalidSql {
            reason: reason.into(),
        });
        self
    }

    /// The columns to read, instead of every one. A name may have its table, as
    /// `users.email`, and an alias, as `users.email as contact`; an aggregate is a
    /// [`Column`], as `col("total").sum().alias("revenue")`, and so is a JSON path, as
    /// `col("meta->plan").alias("plan")`, which reads its text. A list holds names or
    /// [`Column`]s, so they mix as `col(..)`, or in two calls, which add up.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("users").select(["id", "name", "users.email as contact"]);
    /// let totals = Database::table("orders")
    ///     .select([col("user_id"), col("total").sum().alias("revenue")])
    ///     .group_by(["user_id"]);
    /// ```
    pub fn select<I>(mut self, columns: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<Selected>,
    {
        self.query
            .columns
            .extend(columns.into_iter().map(|column| column.into().0));
        self
    }

    /// A column that is an expression, as `count(*) AS total`, with a `?` for each value.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("orders")
    ///     .select(["user_id"])
    ///     .select_raw(raw("total * ? AS with_taxes").bind(1.1));
    /// ```
    pub fn select_raw(mut self, sql: impl Into<RawExpr>) -> Self {
        self.query.columns.push(Selection::Raw(sql.into()));
        self
    }

    /// The query as a column of another one's `select()`, with its name in the rows. It
    /// selects one column, and reads the other query's columns with `col()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let posts = Database::table("posts")
    ///     .select([col("*").count()])
    ///     .filter(col("posts.user_id").eq(col("users.id")));
    /// let users = Database::table("users")
    ///     .select(["name"])
    ///     .select([posts.alias("posts_count")]);
    /// ```
    pub fn alias(self, name: impl Into<String>) -> Selected {
        Selected(Selection::Expr {
            expr: Operand::from(self).0,
            alias: Some(name.into()),
        })
    }

    /// Read another table, as `Database::table()` does: a name with an optional alias.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("users").from("archived_users as a");
    /// ```
    pub fn from(mut self, table: impl Into<String>) -> Self {
        self.query.source = Some(Source::Table(table.into()));
        self
    }

    /// Read from an expression, as a function that returns rows.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("users").from_raw(raw("generate_series(1, ?) AS n").bind(10));
    /// ```
    pub fn from_raw(mut self, sql: impl Into<RawExpr>) -> Self {
        self.query.source = Some(Source::Raw(sql.into()));
        self
    }

    /// Join a table, a name with an optional alias, on a condition: `INNER JOIN`, so a row
    /// without a match in the other table is left out. The condition is the one of
    /// [`QueryBuilder::filter()`], so it may compare with values too.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let lines = Database::table("orders as o")
    ///     .join("users as u", col("u.id").eq(col("o.user_id")))
    ///     .select(["o.id", "u.email"]);
    /// ```
    pub fn join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.join_table(JoinKind::Inner, table.into(), Some(on.into()))
    }

    /// Join a table and keep the rows of the query without a match, with `NULL` in the
    /// columns of the table: `LEFT JOIN`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let lines = Database::table("orders as o").left_join(
    ///     "refunds as r",
    ///     col("r.order_id").eq(col("o.id")) & col("r.status").eq("approved"),
    /// );
    /// ```
    pub fn left_join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.join_table(JoinKind::Left, table.into(), Some(on.into()))
    }

    /// Join a table and keep its rows without a match, with `NULL` in the columns of the
    /// query: `RIGHT JOIN`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let rents = Database::table("users").right_join("rents", col("users.id").eq(col("rents.user_id")));
    /// ```
    pub fn right_join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.join_table(JoinKind::Right, table.into(), Some(on.into()))
    }

    /// The same as [`QueryBuilder::left_join()`], written `LEFT OUTER JOIN`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let users = Database::table("users").left_outer_join("rents", col("users.id").eq(col("rents.user_id")));
    /// ```
    pub fn left_outer_join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.join_table(JoinKind::LeftOuter, table.into(), Some(on.into()))
    }

    /// The same as [`QueryBuilder::right_join()`], written `RIGHT OUTER JOIN`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let rents = Database::table("users").right_outer_join("rents", col("users.id").eq(col("rents.user_id")));
    /// ```
    pub fn right_outer_join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.join_table(JoinKind::RightOuter, table.into(), Some(on.into()))
    }

    /// Join a table and keep the rows of both without a match: `FULL OUTER JOIN`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let both = Database::table("users").full_outer_join("rents", col("users.id").eq(col("rents.user_id")));
    /// ```
    pub fn full_outer_join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.join_table(JoinKind::FullOuter, table.into(), Some(on.into()))
    }

    /// Every row of the query with every row of the table, without a condition:
    /// `CROSS JOIN`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let variants = Database::table("sizes").cross_join("colors");
    /// ```
    pub fn cross_join(self, table: impl Into<String>) -> Self {
        self.join_table(JoinKind::Cross, table.into(), None)
    }

    /// A join written in SQL, with a `?` for each value, for what the other joins do not
    /// write.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("users")
    ///     .join_raw(raw("JOIN LATERAL (SELECT * FROM rents WHERE rents.user_id = users.id LIMIT ?) AS r ON TRUE").bind(3));
    /// ```
    pub fn join_raw(mut self, sql: impl Into<RawExpr>) -> Self {
        self.query.joins.push(Join::Raw(sql.into()));
        self
    }

    fn join_table(mut self, kind: JoinKind, table: String, on: Option<Condition>) -> Self {
        self.query.joins.push(Join::Table {
            kind,
            table,
            on: on.map(|on| Box::new(on.0)),
        });
        self
    }

    /// Only the rows that match the condition. Each call is its own group in the SQL, so an
    /// `|` in one never escapes another, and `None`, as of
    /// [`Column::eq_if_some()`], adds nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("users")
    ///     .filter(col("active").eq(true))
    ///     .filter(col("role").eq("admin") | col("role").eq("owner"));
    /// ```
    pub fn filter(mut self, condition: impl Into<Option<Condition>>) -> Self {
        if let Some(condition) = condition.into() {
            self.query.conditions.push(condition.0);
        }
        self
    }

    /// One row for each group of rows with the same values in the columns: `GROUP BY`.
    /// The other columns of `select()` are aggregates, as `col("total").sum()`. Calls add
    /// up. A JSON path groups by the text of its value, as `group_by(["meta->plan"])`, when
    /// its keys are ASCII letters, digits, `_` and `-`; for another key, select the path
    /// with an alias that is not a column of the table, and group by the alias. In
    /// `having()`, a grouped path compares with a text, as `col("meta->plan").eq("pro")`:
    /// with a number it reads the JSON, which is not what it grouped, and PostgreSQL
    /// refuses it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let totals = Database::table("orders")
    ///     .select(["user_id"])
    ///     .select([col("total").sum().alias("revenue")])
    ///     .group_by(["user_id"]);
    /// let by_plan = Database::table("users")
    ///     .select([col("meta->plan").alias("plan"), col("*").count().alias("users")])
    ///     .group_by(["meta->plan"]);
    /// ```
    pub fn group_by<I>(mut self, columns: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        self.query.groups.extend(
            columns
                .into_iter()
                .map(|column| Group::Column(column.into())),
        );
        self
    }

    /// A part of `GROUP BY` written in SQL, with a `?` for each value.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let days = Database::table("orders")
    ///     .select_raw("created_at::date AS day")
    ///     .select([col("*").count().alias("orders")])
    ///     .group_by_raw("created_at::date");
    /// ```
    pub fn group_by_raw(mut self, sql: impl Into<RawExpr>) -> Self {
        self.query.groups.push(Group::Raw(sql.into()));
        self
    }

    /// Only the groups that match the condition: `HAVING`, as [`QueryBuilder::filter()`]
    /// for the rows. Write the aggregate again instead of its alias, which PostgreSQL does
    /// not see there. Each call is its own group in the SQL.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let busy = Database::table("orders")
    ///     .select(["user_id"])
    ///     .group_by(["user_id"])
    ///     .having(col("*").count().gt(10) | col("total").sum().ge(1000));
    /// ```
    pub fn having(mut self, condition: impl Into<Option<Condition>>) -> Self {
        if let Some(condition) = condition.into() {
            self.query.having.push(condition.0);
        }
        self
    }

    /// A condition of `HAVING` written in SQL, with a `?` for each value; the same as
    /// `having(raw(..))`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let busy = Database::table("orders")
    ///     .select(["user_id"])
    ///     .group_by(["user_id"])
    ///     .having_raw(raw("count(*) > ?").bind(10));
    /// ```
    pub fn having_raw(self, sql: impl Into<RawExpr>) -> Self {
        self.having(Condition::from(sql.into()))
    }

    /// Keep the rows where one of the fields has the text, ignoring the case: one group of
    /// `contains()`, `(name ILIKE ? OR email ILIKE ?)`. A field may be a JSON path, as
    /// `meta->title`. `%` and `_` of the text are only themselves, and an empty text adds
    /// nothing, for the box of a search.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let term = "ana";
    /// let users = Database::table("users").search(["name", "email"], term);
    /// ```
    pub fn search<I>(mut self, fields: I, text: impl AsRef<str>) -> Self
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        let text = text.as_ref();
        let fields: Vec<String> = fields.into_iter().map(Into::into).collect();

        if text.is_empty() || fields.is_empty() {
            self.searched = Some(Searched::Nothing(self.query.conditions.len()));
            return self;
        }

        let any = fields
            .into_iter()
            .map(|field| col(field).contains(text).0)
            .collect();

        self.query.conditions.push(Cond::Any(any));
        self.searched = Some(Searched::Added(self.query.conditions.len() - 1));
        self
    }

    /// Make the `search()` just before it ignore accents, so `cafe` finds `Café`:
    /// `unaccent(name) ILIKE unaccent(?)`. It needs the extension `unaccent` of PostgreSQL:
    /// `CREATE EXTENSION IF NOT EXISTS unaccent`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let users = Database::table("users").search(["name"], "cafe").unaccent();
    /// ```
    pub fn unaccent(mut self) -> Self {
        let conditions = self.query.conditions.len();

        match self.searched.take() {
            Some(Searched::Added(index)) if index + 1 == conditions => {
                let cond =
                    std::mem::replace(&mut self.query.conditions[index], Cond::All(Vec::new()));

                self.query.conditions[index] = Cond::Unaccent(Box::new(cond));
                self
            }
            Some(Searched::Nothing(count)) if count == conditions => self,
            _ => self
                .fail("`unaccent()` changes the `search()` just before it: call `search()` first"),
        }
    }

    /// Sort by the column, from the smallest. Calls add up: the second one breaks the ties
    /// of the first. A JSON path sorts by its text, and a [`full_text()`] search puts the
    /// most relevant rows first.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("users").order_by("name").order_by("id");
    /// let articles = Database::table("articles").order_by(full_text(["title"], "rust"));
    /// ```
    pub fn order_by(self, column: impl Into<Ordered>) -> Self {
        self.order(column.into().0, false)
    }

    /// Sort by the column, from the largest. A [`full_text()`] search has one order: the
    /// most relevant rows first, as in [`order_by()`](Self::order_by).
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("users").order_by_desc("age");
    /// ```
    pub fn order_by_desc(self, column: impl Into<Ordered>) -> Self {
        self.order(column.into().0, true)
    }

    /// Sort by an expression, with its direction in the text.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("threads").order_by_raw("coalesce(replied_at, created_at) DESC");
    /// ```
    pub fn order_by_raw(self, sql: impl Into<RawExpr>) -> Self {
        self.order(OrderBy::Raw(sql.into()), false)
    }

    /// The newest first: sort by a date from the largest.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("logins").latest("created_at").limit(10);
    /// ```
    pub fn latest(self, column: impl Into<String>) -> Self {
        self.order_by_desc(column.into())
    }

    /// The oldest first: sort by a date from the smallest.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("logins").oldest("created_at");
    /// ```
    pub fn oldest(self, column: impl Into<String>) -> Self {
        self.order_by(column.into())
    }

    /// Put the rows whose column is `NULL` first, in the order just before. PostgreSQL puts
    /// them last from the smallest, and first from the largest.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("users").order_by("last_login_at").nulls_first();
    /// ```
    pub fn nulls_first(self) -> Self {
        self.nulls(Nulls::First, "nulls_first")
    }

    /// Put the rows whose column is `NULL` last, in the order just before.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("users").order_by_desc("age").nulls_last().limit(10);
    /// ```
    pub fn nulls_last(self) -> Self {
        self.nulls(Nulls::Last, "nulls_last")
    }

    fn order(mut self, by: OrderBy, descending: bool) -> Self {
        self.query.orders.push(Order {
            by,
            descending,
            nulls: None,
        });
        self
    }

    fn nulls(mut self, nulls: Nulls, method: &str) -> Self {
        match self.query.orders.last_mut() {
            Some(order) => {
                order.nulls = Some(nulls);
                self
            }
            None => self.fail(&format!(
                "`{method}()` changes the order just before it: call `order_by()` first"
            )),
        }
    }

    /// At most this many rows.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("users").order_by("id").limit(20);
    /// ```
    pub fn limit(mut self, limit: u64) -> Self {
        self.query.limit = Some(limit);
        self
    }

    /// Skip this many rows first.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let third_page = Database::table("users").order_by("id").offset(40).limit(20);
    /// ```
    pub fn offset(mut self, offset: u64) -> Self {
        self.query.offset = Some(offset);
        self
    }

    /// Lock the rows that the query reads until its transaction ends: another transaction
    /// that writes, deletes or locks them waits. Use it inside a transaction: outside one,
    /// the lock ends with the query. A query that locks reads from the primary.
    ///
    /// The lock methods may come in any order: `.skip_locked().for_update()` is
    /// `.for_update().skip_locked()`. The writes refuse a lock: `update()`, `delete()` and
    /// `increment()` lock the rows they change already, and to skip locked rows they filter
    /// by a subquery that locks, as in [`QueryBuilder::skip_locked()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// Database::transaction(async || {
    ///     let stock = Database::table("stock").filter(col("id").eq(7)).for_update().find_or_fail().await?;
    ///     let quantity = stock.get::<i32>("quantity")? - 1;
    ///
    ///     Database::table("stock").filter(col("id").eq(7)).update(json!({ "quantity": quantity })).await?;
    ///
    ///     Ok::<(), DatabaseError>(())
    /// })
    /// .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn for_update(self) -> Self {
        self.lock(|lock| lock.strength = Strength::Update)
    }

    /// Lock the rows as [`QueryBuilder::for_update()`], but let a row of another table
    /// point to them meanwhile, as an order created for a locked customer. Use it when the
    /// transaction changes the rows without changing their key.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let customer = Database::table("customers").filter(col("id").eq(7)).for_no_key_update();
    /// ```
    pub fn for_no_key_update(self) -> Self {
        self.lock(|lock| lock.strength = Strength::NoKeyUpdate)
    }

    /// Lock the rows against writes until the transaction ends: other transactions may
    /// still read them and lock them with `for_share()`, but one that writes or deletes
    /// them waits.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let plan = Database::table("plans").filter(col("id").eq(3)).for_share();
    /// ```
    pub fn for_share(self) -> Self {
        self.lock(|lock| lock.strength = Strength::Share)
    }

    /// Leave out the rows that another transaction locked, instead of waiting for them, so
    /// that each worker takes different rows. Without another lock method, it locks for
    /// update.
    ///
    /// To change the row that it takes, compare with `eq()`, which runs the subquery once.
    /// With `is_in()`, PostgreSQL may run it again for each row, and each run takes another
    /// row. To take several rows, read their ids with `pluck()` in a transaction, then
    /// change them by `is_in()` of the ids.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let next = Database::table("jobs")
    ///     .select(["id"])
    ///     .filter(col("reserved_at").is_null())
    ///     .order_by("id")
    ///     .limit(1)
    ///     .skip_locked();
    ///
    /// Database::table("jobs")
    ///     .filter(col("id").eq(next))
    ///     .update(json!({ "reserved_at": "2027-01-01T10:00:00Z" }))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn skip_locked(self) -> Self {
        self.lock(|lock| lock.wait = Wait::Skip)
    }

    /// Fail at once when another transaction locked a row of the query, instead of waiting
    /// for it. Without another lock method, it locks for update. The failure ends the
    /// transaction, unless the query runs in a nested one.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let seat = Database::table("seats").filter(col("id").eq(12)).for_update().no_wait();
    /// ```
    pub fn no_wait(self) -> Self {
        self.lock(|lock| lock.wait = Wait::Fail)
    }

    /// Lock only the rows of these tables of a join, by their alias, or by their name
    /// without the schema when they have none. Without another lock method, it locks for
    /// update; an empty list locks the rows of every table.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let order = Database::table("orders as o")
    ///     .join("customers as c", col("c.id").eq(col("o.customer_id")))
    ///     .filter(col("o.id").eq(7))
    ///     .for_update()
    ///     .lock_only(["o"]);
    /// ```
    pub fn lock_only<I>(self, tables: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        let tables = tables.into_iter().map(Into::into).collect();

        self.lock(|lock| lock.tables = tables)
    }

    /// Change the lock of the query, which locks for update when it had none.
    fn lock(mut self, change: impl FnOnce(&mut Lock)) -> Self {
        change(self.query.lock.get_or_insert_with(Lock::default));
        self
    }

    /// Change the query only when the condition is true.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let only_verified = true;
    /// let query = Database::table("users")
    ///     .when(only_verified, |query| query.filter(col("email_verified_at").is_not_null()));
    /// ```
    pub fn when(self, condition: bool, change: impl FnOnce(Self) -> Self) -> Self {
        if condition { change(self) } else { self }
    }

    /// Change the query only when there is a value, which the function receives.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let per_page: Option<u64> = Some(25);
    /// let query = Database::table("users").when_some(per_page, |query, limit| query.limit(limit));
    /// ```
    pub fn when_some<T>(self, value: Option<T>, change: impl FnOnce(Self, T) -> Self) -> Self {
        match value {
            Some(value) => change(self, value),
            None => self,
        }
    }

    /// Read from the primary, even when the connection has replicas. See
    /// `Raw::use_write_connection()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let query = Database::table("orders").filter(col("id").eq(7)).use_write_connection();
    /// ```
    pub fn use_write_connection(mut self) -> Self {
        self.primary = true;
        self
    }

    /// Run in the transaction, which must be of the connection of the query: a model runs
    /// on its own connection, and a transaction of another would read another database.
    pub(crate) fn in_transaction(mut self, transaction: &crate::Transaction) -> Self {
        let (connection, scope) = transaction.parts();

        match &self.target {
            Target::Connection(Ok(own)) | Target::Transaction(own, _)
                if own.name() != connection.name() =>
            {
                let reason = format!(
                    "the transaction is of the connection `{}`, and the query of `{}`",
                    connection.name(),
                    own.name()
                );

                self.fail(&reason)
            }
            Target::Connection(Err(_)) => self,
            _ => {
                self.target = Target::Transaction(connection, scope);
                self
            }
        }
    }

    /// The most time that PostgreSQL may take to run the query: past it, the query stops with
    /// [`DatabaseError::QueryTimeout`]. It replaces the `statement_timeout` of the connection
    /// for this query only, in a transaction too, where the timeout ends the transaction, as
    /// any error. Below a millisecond is a millisecond. The count of `paginate()` and each
    /// group of `chunk_by_id()` have it too.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use std::time::Duration;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let report = Database::table("orders")
    ///     .select_raw("date_trunc('month', created_at) AS month, sum(total) AS total")
    ///     .group_by(["month"])
    ///     .timeout(Duration::from_secs(5))
    ///     .find_many()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// The SQL that the query sends, with `$1`, `$2` for the values, and the values, without
    /// running it. Logs never show the values; a test may read them here.
    ///
    /// # Errors
    ///
    /// What is wrong with the query, as a name that is not a name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let statement = Database::table("users").filter(col("age").ge(18)).to_sql()?;
    ///
    /// assert_eq!(statement.sql(), r#"SELECT * FROM "users" WHERE "age" >= $1"#);
    /// # Ok::<(), DatabaseError>(())
    /// ```
    pub fn to_sql(&self) -> Result<Statement, DatabaseError> {
        let sql = self.compile()?;
        let (text, values) = crate::sql::postgres(&sql.text, sql.values)?;

        Ok(Statement::new(text, values).limited(self.timeout))
    }

    /// The first row, or `None`.
    ///
    /// # Errors
    ///
    /// The error of the database, or of the query.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let user = Database::table("users").filter(col("email").eq("ana@example.com")).find().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn find(mut self) -> Result<Option<Record>, DatabaseError> {
        self.query.limit = Some(1);

        Ok(self.fetch().await?.into_iter().next())
    }

    /// The first row, decoded. See [`QueryBuilder::find()`].
    ///
    /// # Errors
    ///
    /// The error of the database, or a row that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct User {
    ///     id: i64,
    ///     name: String,
    /// }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let user = Database::table("users").filter(col("id").eq(7)).find_as::<User>().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn find_as<T: DeserializeOwned>(self) -> Result<Option<T>, DatabaseError> {
        self.find()
            .await?
            .map(|record| record.deserialize())
            .transpose()
    }

    /// The first row, or [`DatabaseError::NotFoundData`]: a 404 in a request.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::NotFoundData`] when no row matches, or the error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let user = Database::table("users").filter(col("id").eq(7)).find_or_fail().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn find_or_fail(self) -> Result<Record, DatabaseError> {
        let connection = self.connection_name();

        self.find()
            .await?
            .ok_or(DatabaseError::NotFoundData { connection })
    }

    /// The first row decoded, or [`DatabaseError::NotFoundData`].
    ///
    /// # Errors
    ///
    /// [`DatabaseError::NotFoundData`] when no row matches, the error of the database, or
    /// a row that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct User {
    ///     name: String,
    /// }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let user: User = Database::table("users").filter(col("id").eq(7)).find_or_fail_as().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn find_or_fail_as<T: DeserializeOwned>(self) -> Result<T, DatabaseError> {
        self.find_or_fail().await?.deserialize()
    }

    /// The first row, or what the function gives when no row matches.
    ///
    /// # Errors
    ///
    /// The error of the database, or of the function.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let settings = Database::table("settings")
    ///     .filter(col("user_id").eq(7))
    ///     .find_or(async || Database::table("settings").filter(col("user_id").is_null()).find_or_fail().await)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn find_or<F, Fut>(self, otherwise: F) -> Result<Record, DatabaseError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Record, DatabaseError>>,
    {
        match self.find().await? {
            Some(record) => Ok(record),
            None => otherwise().await,
        }
    }

    /// Every row that matches.
    ///
    /// # Errors
    ///
    /// The error of the database, or of the query.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let users = Database::table("users").filter(col("active").eq(true)).find_many().await?;
    ///
    /// for user in &users {
    ///     println!("{}", user.get::<String>("name")?);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn find_many(self) -> Result<Vec<Record>, DatabaseError> {
        self.fetch().await
    }

    /// Every row that matches, decoded.
    ///
    /// # Errors
    ///
    /// The error of the database, or a row that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct User {
    ///     id: i64,
    ///     name: String,
    /// }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let users = Database::table("users").order_by("name").find_many_as::<User>().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn find_many_as<T: DeserializeOwned>(self) -> Result<Vec<T>, DatabaseError> {
        self.fetch()
            .await?
            .iter()
            .map(Record::deserialize)
            .collect()
    }

    /// Whether any row matches.
    ///
    /// # Errors
    ///
    /// The error of the database, or of the query.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let taken = Database::table("users").filter(col("email").eq("ana@example.com")).exists().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn exists(mut self) -> Result<bool, DatabaseError> {
        let grouped = !self.query.groups.is_empty() || !self.query.having.is_empty();
        let locked = self.query.lock.is_some();

        // A group by an alias of `select()` needs its columns, and so does the order of a
        // lock, which chooses the row that it takes.
        if !(grouped || locked) || self.query.columns.is_empty() {
            self.query.columns = vec![Selection::Raw(raw("1"))];
        }

        if !locked {
            self.query.orders.clear();
        }

        self.query.limit = Some(1);

        Ok(!self.fetch().await?.is_empty())
    }

    /// One column of the first row, or `None` when no row matches. Use an `Option` as `T`
    /// when the column may be `NULL`. A column already in `select()`, by its name or its
    /// alias, keeps the select, so an order or a group by an alias still works.
    ///
    /// # Errors
    ///
    /// The error of the database, or a value that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let email: Option<String> = Database::table("users").filter(col("id").eq(7)).pluck("email").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn pluck<T: DeserializeOwned>(
        mut self,
        column: impl Into<String>,
    ) -> Result<Option<T>, DatabaseError> {
        let plucked = self.pluck_column(column.into());

        self.query.limit = Some(1);
        self.fetch()
            .await?
            .first()
            .map(|row| plucked.read(row))
            .transpose()
    }

    /// One column of every row that matches. A column already in `select()`, by its name or
    /// its alias, keeps the select, as [`pluck()`](Self::pluck).
    ///
    /// # Errors
    ///
    /// The error of the database, or a value that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let titles: Vec<String> = Database::table("posts").filter(col("featured").eq(true)).pluck_many("title").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn pluck_many<T: DeserializeOwned>(
        mut self,
        column: impl Into<String>,
    ) -> Result<Vec<T>, DatabaseError> {
        let plucked = self.pluck_column(column.into());

        self.fetch()
            .await?
            .iter()
            .map(|row| plucked.read(row))
            .collect()
    }

    /// Keep the columns when one of them is the column, by its name or its alias, so a
    /// group or an order by an alias keeps its meaning. Otherwise read only the column: a
    /// star or a raw column without `AS` names columns that only the database knows.
    fn pluck_column(&mut self, column: String) -> Plucked {
        let named = self
            .query
            .columns
            .iter()
            .map(output_of)
            .collect::<Option<Vec<_>>>()
            .and_then(|outputs| {
                let (output, _) = outputs.iter().find(|(output, source)| {
                    *output == column || source.as_deref() == Some(column.as_str())
                })?;
                let unique = outputs.iter().filter(|(other, _)| other == output).count() == 1;

                unique.then(|| output.clone())
            });

        if let Some(output) = named {
            return Plucked::Named(output);
        }

        self.query.columns = vec![Selection::Expr {
            expr: Expr::Column(column),
            alias: None,
        }];
        Plucked::First
    }

    /// The SQL of the query, with `?` for each value.
    fn compile(&self) -> Result<compile::Sql, DatabaseError> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }

        compile::select(&self.query)
    }

    /// The query, for a subquery.
    pub(crate) fn into_query(self) -> Result<Query, DatabaseError> {
        match self.error {
            Some(error) => Err(error),
            None => Ok(self.query),
        }
    }

    async fn fetch(self) -> Result<Vec<Record>, DatabaseError> {
        let sql = self.compile()?;

        self.fetch_sql(sql).await
    }

    /// The statement of the SQL, with what the query says of where and how it runs.
    fn statement(&self, sql: compile::Sql) -> Statement {
        let statement = Statement::new(sql.text, sql.values)
            .at(self.place)
            .limited(self.timeout);
        let statement = if self.primary {
            statement.on_primary()
        } else {
            statement
        };

        if self.guarded {
            statement.guarded()
        } else {
            statement
        }
    }

    /// Read the rows of a statement of the query, on its connection.
    async fn fetch_sql(self, sql: compile::Sql) -> Result<Vec<Record>, DatabaseError> {
        let statement = self.statement(sql);

        match self.target {
            Target::Connection(connection) => connection?.fetch(statement).await,
            Target::Transaction(connection, scope) => connection.fetch_in(&scope, statement).await,
        }
    }

    pub(crate) fn connection_name(&self) -> String {
        match &self.target {
            Target::Connection(Ok(connection)) | Target::Transaction(connection, _) => {
                connection.name().to_string()
            }
            Target::Connection(Err(_)) => String::new(),
        }
    }
}

/// Which column of a row `pluck()` reads.
enum Plucked {
    First,
    Named(String),
}

impl Plucked {
    fn read<T: DeserializeOwned>(&self, record: &Record) -> Result<T, DatabaseError> {
        match self {
            Self::First => first_value(record),
            Self::Named(column) => record.get(column),
        }
    }
}

/// The name of a column of `select()` in its rows, with the column it reads when it is a
/// name: `contact` and `users.email` of `users.email as contact`, `email` and `users.email`
/// of `users.email`. `None` when only the database knows it, as for `users.*`.
fn output_of(selection: &Selection) -> Option<(String, Option<String>)> {
    // `users.email` is `email` in the rows.
    let last = |name: &str| name.rsplit('.').next().unwrap_or(name).to_string();
    let star = |name: &str| name == "*" || name.ends_with(".*");

    match selection {
        Selection::Column(name) => match name.split_whitespace().collect::<Vec<_>>()[..] {
            [name] if !star(name) => Some((last(name), Some(name.to_string()))),
            [name, alias] | [name, _, alias] => Some((alias.to_string(), Some(name.to_string()))),
            _ => None,
        },
        Selection::Expr {
            expr: Expr::Column(name),
            alias,
        } if !star(name) && (alias.is_some() || !name.contains("->")) => Some((
            alias.clone().unwrap_or_else(|| last(name)),
            Some(name.clone()),
        )),
        // Without an alias, PostgreSQL names an aggregate after its function.
        Selection::Expr {
            expr: Expr::Aggregate { aggregate, .. },
            alias,
        } => Some((
            alias
                .clone()
                .unwrap_or_else(|| aggregate.function.sql().to_string()),
            None,
        )),
        Selection::Expr { alias, .. } => alias.clone().map(|alias| (alias, None)),
        Selection::Raw(raw) => match raw.sql.as_str().split_whitespace().collect::<Vec<_>>()[..] {
            [.., word, alias] if word.eq_ignore_ascii_case("as") => {
                Some((alias.trim_matches('"').to_string(), None))
            }
            _ => None,
        },
    }
}

/// The value of the only column of a row.
fn first_value<T: DeserializeOwned>(record: &Record) -> Result<T, DatabaseError> {
    let column = record.columns().next().unwrap_or_default().to_string();

    record.get(&column)
}

#[cfg(test)]
mod tests;
