//! The conditions of a query: `col("age").ge(18) & col("active").eq(true)`.

use std::fmt;
use std::ops::{BitAnd, BitOr, Not};

use serde::Serialize;

use super::{Query, QueryBuilder, Selection};
use crate::{RawSql, Value};

/// A column of a query, for its conditions: `col("email")`, `col("users.email")`.
///
/// A model has its own columns, as `User::email`, whose names and types the compiler
/// checks; `col()` is for a query without a model, a joined table or an alias. Its name is
/// checked when the query runs: anything but a name or a JSON path is an error, so it never
/// carries SQL.
///
/// A name with `->` reads inside a JSON column: `col("meta->plan")`, `col("meta->tags->0")`
/// for the first item of an array. When each key of the path is ASCII letters, digits, `_`
/// and `-`, the keys go in the SQL; otherwise they all go as a value. A number, a `bool`, a
/// list or an object compares with the JSON value, so `20` is not the text `"20"`, and
/// `lt()`, `le()`, `gt()`, `ge()` and `between()` compare values of its type only:
/// `lt(18)` matches the numbers below 18, never a text or a `bool`, and `!lt(18)` neither.
/// A text compares with the text of the value, as `like()` does, so `lt("18")` matches the
/// number 100. A missing key and a JSON `null` are `NULL`: they match `is_null()`
/// and no comparison. `*` asks whether one item of an array matches, as
/// `col("meta->roles->*->name").eq("admin")`, with `eq()`, `ne()`, `lt()`, `le()`, `gt()`
/// or `ge()` and a value.
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
///
/// let adult = col("age").ge(18);
/// let edited = col("updated_at").gt(col("created_at")); // two columns
/// let pro = col("meta->plan").eq("pro");
/// let admin = col("meta->roles->*->name").eq("admin");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    name: String,
    /// `sum("total")` and the others, for `select()` and `having()`.
    aggregate: Option<Aggregate>,
    /// Its name in the rows of `select()`.
    alias: Option<String>,
}

/// A function of SQL over the rows of a group, as `sum("total")`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Aggregate {
    pub(crate) function: Function,
    pub(crate) distinct: bool,
}

impl Aggregate {
    /// `count(*)`: how many rows.
    pub(crate) fn rows() -> Self {
        Self {
            function: Function::Count,
            distinct: false,
        }
    }
}

/// The aggregate functions of SQL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Function {
    Count,
    Sum,
    Avg,
    Min,
    Max,
}

impl Function {
    pub(crate) fn sql(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Sum => "sum",
            Self::Avg => "avg",
            Self::Min => "min",
            Self::Max => "max",
        }
    }
}

/// A column of a query, by its name. See [`Column`].
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
///
/// let query = Database::table("users").filter(col("email").eq("ana@example.com"));
/// ```
pub fn col(name: impl Into<String>) -> Column {
    Column {
        name: name.into(),
        aggregate: None,
        alias: None,
    }
}

/// What a condition compares a column with: a value that `serde` writes, another
/// [`Column`], a [`QueryBuilder`] as a subquery, or [`raw()`] SQL. Methods take
/// `impl Into<Operand>`, so it is never written by hand.
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
/// use athenna_database::Operand;
///
/// let value: Operand = 18.into();
/// let column: Operand = col("created_at").into();
/// ```
#[derive(Clone)]
pub struct Operand(pub(crate) Expr);

impl<T: Serialize> From<T> for Operand {
    fn from(value: T) -> Self {
        Self(match Value::from_serialize(value) {
            Ok(value) => Expr::Value(value),
            Err(_) => Expr::Unwritable,
        })
    }
}

impl From<Column> for Operand {
    fn from(column: Column) -> Self {
        Self(column.expr())
    }
}

impl From<QueryBuilder> for Operand {
    fn from(query: QueryBuilder) -> Self {
        Self(match query.into_query() {
            Ok(query) => Expr::Query(Box::new(query)),
            Err(error) => Expr::Failed(error),
        })
    }
}

impl From<RawExpr> for Operand {
    fn from(raw: RawExpr) -> Self {
        Self(Expr::Raw(raw))
    }
}

impl fmt::Debug for Operand {
    /// What it is, never its value.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self.0 {
            Expr::Column(_) | Expr::Aggregate { .. } => "Operand::Column",
            Expr::Value(_) | Expr::Unwritable => "Operand::Value",
            Expr::Query(_) | Expr::Failed(_) => "Operand::Query",
            Expr::Raw(_) | Expr::Relevance(_) => "Operand::Raw",
        })
    }
}

/// A column of `select()`: a name, as `"users.email as contact"`, or a [`Column`] with
/// its aggregate, as `col("total").sum().alias("revenue")`. Methods take
/// `impl Into<Selected>`, so it is never written by hand.
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
/// use athenna_database::Selected;
///
/// let name: Selected = "users.name as author".into();
/// let revenue: Selected = col("total").sum().alias("revenue").into();
/// ```
#[derive(Clone)]
pub struct Selected(pub(crate) Selection);

impl From<&str> for Selected {
    fn from(name: &str) -> Self {
        Self(Selection::Column(name.into()))
    }
}

impl From<String> for Selected {
    fn from(name: String) -> Self {
        Self(Selection::Column(name))
    }
}

impl From<&String> for Selected {
    fn from(name: &String) -> Self {
        Self(Selection::Column(name.clone()))
    }
}

impl From<Column> for Selected {
    fn from(mut column: Column) -> Self {
        let alias = column.alias.take();

        Self(Selection::Expr {
            expr: column.expr(),
            alias,
        })
    }
}

impl fmt::Debug for Selected {
    /// The SQL of the column, never a value.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = super::compile::selection_text(&self.0);

        formatter.debug_tuple("Selected").field(&text).finish()
    }
}

/// One side of a comparison.
#[derive(Clone)]
pub(crate) enum Expr {
    Column(String),
    /// An aggregate of a column, as `sum("total")`.
    Aggregate {
        aggregate: Aggregate,
        column: String,
    },
    Value(Value),
    /// A value that `serde` could not write.
    Unwritable,
    Query(Box<Query>),
    /// A subquery that already failed, as with a bad name.
    Failed(crate::DatabaseError),
    Raw(RawExpr),
    /// How well a row matches a full-text search, `ts_rank(..)`.
    Relevance(Box<FullText>),
}

/// A part of SQL with its values, for what the query builder does not write: a condition,
/// a column of `select_raw()`, an order. Its text is a `&'static str`, or a
/// [`RawSql::unchecked()`], as in `Database::raw()`, and each `?` is a value.
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
///
/// let query = Database::table("players").filter(raw("score * ? > ?").bind(1.5).bind(1000));
/// ```
#[derive(Clone)]
pub struct RawExpr {
    pub(crate) sql: RawSql,
    pub(crate) values: Vec<Value>,
    /// The position of a value that `serde` could not write.
    pub(crate) unwritable: Option<usize>,
}

/// A part of SQL with its values. See [`RawExpr`].
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
///
/// let query = Database::table("users").filter(raw("lower(email) = ?").bind("ana@example.com"));
/// ```
pub fn raw(sql: impl Into<RawSql>) -> RawExpr {
    RawExpr {
        sql: sql.into(),
        values: Vec::new(),
        unwritable: None,
    }
}

impl RawExpr {
    /// The value of the next `?`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let recent = raw("created_at > now() - ? * interval '1 day'").bind(7);
    /// ```
    pub fn bind(mut self, value: impl Serialize) -> Self {
        match Value::from_serialize(value) {
            Ok(value) => self.values.push(value),
            Err(_) => {
                self.unwritable.get_or_insert(self.values.len() + 1);
                self.values.push(Value::Null);
            }
        }
        self
    }
}

impl From<&'static str> for RawExpr {
    fn from(sql: &'static str) -> Self {
        raw(sql)
    }
}

impl From<RawSql> for RawExpr {
    fn from(sql: RawSql) -> Self {
        raw(sql)
    }
}

impl fmt::Debug for RawExpr {
    /// The text and how many values, never the values.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RawExpr")
            .field("sql", &self.sql.as_str())
            .field("values", &self.values.len())
            .finish()
    }
}

/// A condition of a query, for `filter()`. Combine them with `&` (and), `|` (or) and `!`
/// (not), and group them with parentheses, as in Rust:
///
/// | Method | SQL |
/// | --- | --- |
/// | `eq`, `ne` | `=`, `<>`; with `None` (a `NULL`), `IS NULL`, `IS NOT NULL` |
/// | `gt`, `ge`, `lt`, `le` | `>`, `>=`, `<`, `<=` |
/// | `like`, `ilike` | `LIKE`, `ILIKE` (ignores the case) |
/// | `starts_with`, `ends_with`, `contains` | `ILIKE`, with `%`, `_` and `\` of the text escaped |
/// | `is_in`, `is_not_in` | a list or a subquery |
/// | `between`, `not_between` | both ends included |
/// | `is_null`, `is_not_null` | `IS NULL`, `IS NOT NULL` |
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
///
/// let staff = col("role").eq("admin") | col("role").eq("owner");
/// let query = Database::table("users").filter(col("active").eq(true) & staff);
/// ```
#[derive(Clone)]
pub struct Condition(pub(crate) Cond);

/// The condition, as data for the generator.
#[derive(Clone)]
pub(crate) enum Cond {
    All(Vec<Cond>),
    Any(Vec<Cond>),
    Not(Box<Cond>),
    Compare {
        left: Expr,
        op: Op,
        right: Expr,
    },
    Null {
        expr: Expr,
        not: bool,
    },
    In {
        expr: Expr,
        list: Expr,
        not: bool,
    },
    Between {
        expr: Expr,
        low: Expr,
        high: Expr,
        not: bool,
    },
    Exists {
        query: Expr,
        not: bool,
    },
    Raw(RawExpr),
    FullText(Box<FullText>),
    /// A pattern that compares without accents, `unaccent(a) ILIKE unaccent(?)`.
    Unaccent(Box<Cond>),
    /// Rows that compare in order, as `(created_at, id) > (?, ?)` of the cursor of a page.
    Rows {
        left: Vec<Expr>,
        op: Op,
        right: Vec<Expr>,
    },
}

/// An operator of a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Like,
    ILike,
}

impl fmt::Debug for Condition {
    /// The SQL of the condition, with `?` for each value; never the values.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = super::compile::condition_text(&self.0);

        formatter.debug_tuple("Condition").field(&text).finish()
    }
}

impl Column {
    /// The column, or its aggregate, as one side of a condition.
    pub(crate) fn expr(self) -> Expr {
        match self.aggregate {
            None => Expr::Column(self.name),
            Some(aggregate) => Expr::Aggregate {
                aggregate,
                column: self.name,
            },
        }
    }

    fn aggregate(self, function: Function, distinct: bool) -> Self {
        Self {
            aggregate: Some(Aggregate { function, distinct }),
            ..self
        }
    }

    /// How many rows, or `col("*")` for every row, as `count(*)`; a column counts its
    /// values that are not `NULL`. For `select()` and `having()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let busy = Database::table("orders")
    ///     .select(["user_id"])
    ///     .select([col("*").count().alias("orders")])
    ///     .group_by(["user_id"])
    ///     .having(col("*").count().gt(10));
    /// ```
    pub fn count(self) -> Self {
        self.aggregate(Function::Count, false)
    }

    /// How many different values, as `count(DISTINCT email)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let buyers = Database::table("orders").select([col("user_id").count_distinct().alias("buyers")]);
    /// ```
    pub fn count_distinct(self) -> Self {
        self.aggregate(Function::Count, true)
    }

    /// The sum of the values, as `sum(total)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let totals = Database::table("orders")
    ///     .select(["user_id"])
    ///     .select([col("total").sum().alias("lifetime_total")])
    ///     .group_by(["user_id"]);
    /// ```
    pub fn sum(self) -> Self {
        self.aggregate(Function::Sum, false)
    }

    /// The average of the values, as `avg(stars)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let rated = Database::table("reviews")
    ///     .select(["product_id"])
    ///     .group_by(["product_id"])
    ///     .having(col("stars").avg().ge(4));
    /// ```
    pub fn avg(self) -> Self {
        self.aggregate(Function::Avg, false)
    }

    /// The lowest value, as `min(price)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let cheapest = Database::table("products")
    ///     .select(["category_id"])
    ///     .select([col("price").min().alias("from")])
    ///     .group_by(["category_id"]);
    /// ```
    pub fn min(self) -> Self {
        self.aggregate(Function::Min, false)
    }

    /// The highest value, as `max(created_at)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let last_login = Database::table("logins")
    ///     .select(["user_id"])
    ///     .select([col("created_at").max().alias("last_login")])
    ///     .group_by(["user_id"]);
    /// ```
    pub fn max(self) -> Self {
        self.aggregate(Function::Max, false)
    }

    /// The name of the column, or of its aggregate, in the rows of `select()`. A condition
    /// leaves it out.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let totals = Database::table("orders")
    ///     .select([col("user_id"), col("total").sum().alias("revenue")])
    ///     .group_by(["user_id"]);
    /// ```
    pub fn alias(self, alias: impl Into<String>) -> Self {
        Self {
            alias: Some(alias.into()),
            ..self
        }
    }

    fn compare(self, op: Op, right: impl Into<Operand>) -> Condition {
        Condition(Cond::Compare {
            left: self.expr(),
            op,
            right: right.into().0,
        })
    }

    /// Equal to; `None` is `IS NULL`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let ana = col("name").eq("Ana");
    /// let without_company = col("company_id").eq(None::<u64>); // IS NULL
    /// ```
    pub fn eq(self, value: impl Into<Operand>) -> Condition {
        self.compare(Op::Eq, value)
    }

    /// Not equal to; `None` is `IS NOT NULL`. A row whose column is `NULL` is not
    /// different from a value in SQL, so `ne` leaves it out.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let others = col("role").ne("admin");
    /// ```
    pub fn ne(self, value: impl Into<Operand>) -> Condition {
        self.compare(Op::Ne, value)
    }

    /// Greater than. This and the other comparisons of order or pattern refuse `None`, which
    /// no row would match: skip a missing value with `when_some()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let big = col("total").gt(100);
    /// ```
    pub fn gt(self, value: impl Into<Operand>) -> Condition {
        self.compare(Op::Gt, value)
    }

    /// Greater than or equal to.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let adult = col("age").ge(18);
    /// ```
    pub fn ge(self, value: impl Into<Operand>) -> Condition {
        self.compare(Op::Ge, value)
    }

    /// Less than.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let child = col("age").lt(12);
    /// ```
    pub fn lt(self, value: impl Into<Operand>) -> Condition {
        self.compare(Op::Lt, value)
    }

    /// Less than or equal to.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let cheap = col("price").le(10);
    /// ```
    pub fn le(self, value: impl Into<Operand>) -> Condition {
        self.compare(Op::Le, value)
    }

    /// `LIKE` a pattern, where `%` is any text and `_` any character; the case counts.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let codes = col("code").like("SUMMER%");
    /// ```
    pub fn like(self, pattern: impl Into<Operand>) -> Condition {
        self.compare(Op::Like, pattern)
    }

    /// `ILIKE` a pattern: [`Column::like()`] ignoring the case.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let examples = col("email").ilike("%@EXAMPLE.COM");
    /// ```
    pub fn ilike(self, pattern: impl Into<Operand>) -> Condition {
        self.compare(Op::ILike, pattern)
    }

    /// Starts with the text, ignoring the case. `%` and `_` of the text are only
    /// themselves, so a text from a request never becomes a pattern.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let anas = col("name").starts_with("Ana");
    /// ```
    pub fn starts_with(self, text: impl AsRef<str>) -> Condition {
        let pattern = format!("{}%", escape_like(text.as_ref()));

        self.compare(Op::ILike, pattern)
    }

    /// Ends with the text, ignoring the case. See [`Column::starts_with()`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let examples = col("email").ends_with("@example.com");
    /// ```
    pub fn ends_with(self, text: impl AsRef<str>) -> Condition {
        let pattern = format!("%{}", escape_like(text.as_ref()));

        self.compare(Op::ILike, pattern)
    }

    /// Has the text anywhere, ignoring the case. See [`Column::starts_with()`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let limas = col("name").contains("lima");
    /// ```
    pub fn contains(self, text: impl AsRef<str>) -> Condition {
        let pattern = format!("%{}%", escape_like(text.as_ref()));

        self.compare(Op::ILike, pattern)
    }

    /// [`Column::eq()`] when there is a value, and no condition with `None`: `filter()`
    /// skips it, for the fields of a search that came empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let role: Option<String> = None;
    /// let query = Database::table("users").filter(col("role").eq_if_some(role)); // every role
    /// ```
    pub fn eq_if_some<T: Serialize>(self, value: Option<T>) -> Option<Condition> {
        value.map(|value| self.eq(value))
    }

    /// [`Column::contains()`] when there is a text, and no condition with `None` or an
    /// empty text, as an empty field of a search form.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let name = Some("lima");
    /// let query = Database::table("users").filter(col("name").contains_if_some(name));
    /// ```
    pub fn contains_if_some(self, text: Option<impl AsRef<str>>) -> Option<Condition> {
        text.filter(|text| !text.as_ref().is_empty())
            .map(|text| self.contains(text))
    }

    /// In a list, as a `Vec`, an array or a slice, or in the rows of a subquery. An empty
    /// list matches no row. A subquery runs inside the query that holds it, on its
    /// connection.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let some = col("id").is_in([3, 7, 42]);
    /// let followed = col("user_id").is_in(Database::table("follows").select(["followed_id"]));
    /// ```
    pub fn is_in(self, list: impl Into<Operand>) -> Condition {
        Condition(Cond::In {
            expr: self.expr(),
            list: list.into().0,
            not: false,
        })
    }

    /// Not in a list, or in the rows of a subquery. A row whose column is `NULL` is left
    /// out, as in SQL, but an empty list matches every row. A `None` in the list matches
    /// no row at all, as in SQL.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let open = col("status").is_not_in(["draft", "archived"]);
    /// ```
    pub fn is_not_in(self, list: impl Into<Operand>) -> Condition {
        Condition(Cond::In {
            expr: self.expr(),
            list: list.into().0,
            not: true,
        })
    }

    /// Between two values, or columns, both included.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let some = col("votes").between(1, 100);
    /// ```
    pub fn between(self, low: impl Into<Operand>, high: impl Into<Operand>) -> Condition {
        Condition(Cond::Between {
            expr: self.expr(),
            low: low.into().0,
            high: high.into().0,
            not: false,
        })
    }

    /// Below the first value or above the second.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let outliers = col("weight").not_between(40, 150);
    /// ```
    pub fn not_between(self, low: impl Into<Operand>, high: impl Into<Operand>) -> Condition {
        Condition(Cond::Between {
            expr: self.expr(),
            low: low.into().0,
            high: high.into().0,
            not: true,
        })
    }

    /// `IS NULL`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let active = col("deleted_at").is_null();
    /// ```
    pub fn is_null(self) -> Condition {
        Condition(Cond::Null {
            expr: self.expr(),
            not: false,
        })
    }

    /// `IS NOT NULL`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let verified = col("email_verified_at").is_not_null();
    /// ```
    pub fn is_not_null(self) -> Condition {
        Condition(Cond::Null {
            expr: self.expr(),
            not: true,
        })
    }
}

/// Whether the subquery has a row: `WHERE EXISTS (..)`. It may compare with the columns of
/// the outer query through [`col()`], and runs inside it, on its connection.
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
///
/// let orders = Database::table("orders").filter(col("orders.user_id").eq(col("users.id")));
/// let customers = Database::table("users").filter(exists(orders));
/// ```
pub fn exists(query: QueryBuilder) -> Condition {
    Condition(Cond::Exists {
        query: Operand::from(query).0,
        not: false,
    })
}

impl From<RawExpr> for Condition {
    fn from(raw: RawExpr) -> Self {
        Self(Cond::Raw(raw))
    }
}

impl Condition {
    /// Compare the pattern without accents, so `Café` matches `cafe`: for a `like()`,
    /// `ilike()`, `starts_with()`, `ends_with()` or `contains()`, or an `&` or `|` of
    /// them. It needs the extension `unaccent` of PostgreSQL:
    /// `CREATE EXTENSION IF NOT EXISTS unaccent`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let coffee = col("name").contains("cafe").unaccent();
    /// ```
    pub fn unaccent(self) -> Self {
        Self(Cond::Unaccent(Box::new(self.0)))
    }
}

/// A full-text search of the columns: whether their words have the words of the text. A
/// condition for `filter()`, and an order for `order_by()`, with the most relevant rows
/// first. PostgreSQL splits the text in the language `english`, unless
/// [`FullText::language()`] says another; a GIN index on the same expression makes it
/// fast:
///
/// ```sql
/// CREATE INDEX articles_search ON articles USING GIN
///     ((to_tsvector('english', coalesce(title, '')) || to_tsvector('english', coalesce(body, ''))));
/// ```
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
///
/// let search = full_text(["title", "body"], "query builder");
/// let articles = Database::table("articles").filter(search.clone()).order_by(search).limit(10);
/// ```
pub fn full_text<I>(columns: I, text: impl Into<String>) -> FullText
where
    I: IntoIterator,
    I::Item: Into<String>,
{
    FullText {
        columns: columns.into_iter().map(Into::into).collect(),
        text: text.into(),
        language: None,
        mode: SearchMode::Plain,
    }
}

/// A search of [`full_text()`]. Its methods change how PostgreSQL reads the text.
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
///
/// let search = full_text(["title"], "banco de dados").language("portuguese").phrase();
/// let articles = Database::table("articles").filter(search);
/// ```
#[derive(Clone)]
#[must_use]
pub struct FullText {
    pub(crate) columns: Vec<String>,
    pub(crate) text: String,
    pub(crate) language: Option<String>,
    pub(crate) mode: SearchMode,
}

/// How PostgreSQL reads the text of a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SearchMode {
    /// Every word, in any order: `plainto_tsquery`.
    Plain,
    /// The words next to each other, in order: `phraseto_tsquery`.
    Phrase,
    /// As a search engine reads it: `websearch_to_tsquery`.
    Websearch,
}

impl FullText {
    /// The text search configuration of PostgreSQL, which splits the columns and the text
    /// in words: `english` by default, `portuguese`, or `simple`, which keeps each word as
    /// it is, for any language. Letters, digits and `_` only.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let search = full_text(["title"], "banco de dados").language("portuguese");
    /// ```
    pub fn language(mut self, language: impl Into<String>) -> Self {
        self.language = Some(language.into());
        self
    }

    /// Match the words as a phrase: next to each other, and in order.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let search = full_text(["body"], "query builder").phrase();
    /// ```
    pub fn phrase(mut self) -> Self {
        self.mode = SearchMode::Phrase;
        self
    }

    /// Read the text as a search engine does: quotes make a phrase, `or` joins two words,
    /// and `-` before a word leaves it out.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let search = full_text(["title", "body"], "\"query builder\" -java").websearch();
    /// ```
    pub fn websearch(mut self) -> Self {
        self.mode = SearchMode::Websearch;
        self
    }

    /// How well each row matches, as a number to select: higher is more relevant.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let search = full_text(["title", "body"], "query builder");
    /// let articles = Database::table("articles")
    ///     .select(["title"])
    ///     .select([search.relevance().alias("score")])
    ///     .filter(search.clone())
    ///     .order_by(search);
    /// ```
    pub fn relevance(&self) -> Relevance {
        Relevance(self.clone())
    }
}

impl fmt::Debug for FullText {
    /// The columns, the language and the mode, never the text.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FullText")
            .field("columns", &self.columns)
            .field("language", &self.language.as_deref().unwrap_or("english"))
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

impl From<FullText> for Condition {
    fn from(search: FullText) -> Self {
        Self(Cond::FullText(Box::new(search)))
    }
}

impl From<FullText> for Option<Condition> {
    fn from(search: FullText) -> Self {
        Some(search.into())
    }
}

/// How well a row matches a [`FullText`], from [`FullText::relevance()`]: a column of
/// `select()`.
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
///
/// let score = full_text(["title"], "rust").relevance().alias("score");
/// ```
#[derive(Clone)]
#[must_use]
pub struct Relevance(FullText);

impl Relevance {
    /// Its name in the rows.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// let articles = Database::table("articles")
    ///     .select([full_text(["title"], "rust").relevance().alias("score")]);
    /// ```
    pub fn alias(self, name: impl Into<String>) -> Selected {
        Selected(Selection::Expr {
            expr: Expr::Relevance(Box::new(self.0)),
            alias: Some(name.into()),
        })
    }
}

impl From<Relevance> for Selected {
    fn from(relevance: Relevance) -> Self {
        Self(Selection::Expr {
            expr: Expr::Relevance(Box::new(relevance.0)),
            alias: None,
        })
    }
}

impl fmt::Debug for Relevance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("Relevance").field(&self.0).finish()
    }
}

impl From<RawExpr> for Option<Condition> {
    fn from(raw: RawExpr) -> Self {
        Some(Condition(Cond::Raw(raw)))
    }
}

impl<T: Into<Condition>> BitAnd<T> for Condition {
    type Output = Condition;

    fn bitand(self, other: T) -> Condition {
        let mut all = match self.0 {
            Cond::All(all) => all,
            cond => vec![cond],
        };

        match other.into().0 {
            Cond::All(more) => all.extend(more),
            cond => all.push(cond),
        }

        Condition(Cond::All(all))
    }
}

impl<T: Into<Condition>> BitOr<T> for Condition {
    type Output = Condition;

    fn bitor(self, other: T) -> Condition {
        let mut any = match self.0 {
            Cond::Any(any) => any,
            cond => vec![cond],
        };

        match other.into().0 {
            Cond::Any(more) => any.extend(more),
            cond => any.push(cond),
        }

        Condition(Cond::Any(any))
    }
}

impl Not for Condition {
    type Output = Condition;

    fn not(self) -> Condition {
        match self.0 {
            Cond::Not(cond) => Condition(*cond),
            cond => Condition(Cond::Not(Box::new(cond))),
        }
    }
}

impl<T: Into<Condition>> BitAnd<T> for FullText {
    type Output = Condition;

    fn bitand(self, other: T) -> Condition {
        Condition::from(self) & other
    }
}

impl<T: Into<Condition>> BitOr<T> for FullText {
    type Output = Condition;

    fn bitor(self, other: T) -> Condition {
        Condition::from(self) | other
    }
}

impl Not for FullText {
    type Output = Condition;

    fn not(self) -> Condition {
        !Condition::from(self)
    }
}

impl<T: Into<Condition>> BitAnd<T> for RawExpr {
    type Output = Condition;

    fn bitand(self, other: T) -> Condition {
        Condition::from(self) & other
    }
}

impl<T: Into<Condition>> BitOr<T> for RawExpr {
    type Output = Condition;

    fn bitor(self, other: T) -> Condition {
        Condition::from(self) | other
    }
}

impl Not for RawExpr {
    type Output = Condition;

    fn not(self) -> Condition {
        !Condition::from(self)
    }
}

/// A text for `LIKE` that matches only itself: `\`, `%` and `_` escaped with `\`, the
/// escape of PostgreSQL.
fn escape_like(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for char in text.chars() {
        if matches!(char, '\\' | '%' | '_') {
            escaped.push('\\');
        }

        escaped.push(char);
    }

    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_text_escapes_its_wildcards() {
        assert_eq!(escape_like("50%_off\\"), "50\\%\\_off\\\\");
        assert_eq!(escape_like("Ana"), "Ana");
    }
}
