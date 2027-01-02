//! The query of a model, `User::query()`: the builder of 1b for the rows of one table, whose
//! reads return models.

use std::fmt;
use std::marker::PhantomData;
use std::panic::Location;

use super::Model;
use crate::raw::Target;
use crate::{Condition, DriverFactory, Ordered, QueryBuilder, RawExpr};

/// A query of the rows of a model, from `User::query()`: the methods of
/// [`QueryBuilder`], and reads that return models. It reads the columns of the model with
/// their table, so a join never mixes in the columns of another table.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
///
/// #[model]
/// pub struct User {
///     pub id: i64,
///     pub name: String,
///     pub age: i32,
/// }
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let users: Vec<User> = User::query()
///     .filter(User::age.ge(18))
///     .order_by(User::name)
///     .limit(20)
///     .find_many()
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a query does nothing until it runs, as with `find_many()`"]
pub struct ModelQueryBuilder<M> {
    pub(super) query: QueryBuilder,
    model: PhantomData<fn() -> M>,
}

impl<M> Clone for ModelQueryBuilder<M> {
    fn clone(&self) -> Self {
        Self {
            query: self.query.clone(),
            model: PhantomData,
        }
    }
}

impl<M: Model> fmt::Debug for ModelQueryBuilder<M> {
    /// The model and the query, never the values of the query.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ModelQueryBuilder")
            .field("model", &M::META.name)
            .field("query", &self.query)
            .finish()
    }
}

impl<M: Model> ModelQueryBuilder<M> {
    /// A query of every row of the model, on its connection. `User::query()` calls it.
    #[doc(hidden)]
    #[track_caller]
    pub fn new() -> Self {
        let target = Target::Connection(DriverFactory::fabricate(M::META.connection));

        Self {
            query: QueryBuilder::new(target, M::META.table.into(), Location::caller()),
            model: PhantomData,
        }
    }

    pub(super) fn map(self, change: impl FnOnce(QueryBuilder) -> QueryBuilder) -> Self {
        Self {
            query: change(self.query),
            model: PhantomData,
        }
    }

    /// Keep the rows that match, as [`QueryBuilder::filter()`]. The conditions of many
    /// calls must all match; `None` adds nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub age: i32, pub role: String }
    /// let query = User::query()
    ///     .filter(User::age.ge(18) & (User::role.eq("admin") | User::role.eq("owner")))
    ///     .filter(col("users.age").lt(65)); // `col()` too
    /// ```
    pub fn filter(self, condition: impl Into<Option<Condition>>) -> Self {
        self.map(|query| query.filter(condition))
    }

    /// `INNER JOIN`, to filter or order by the columns of another table. The rows stay the
    /// models: only the columns of the model are read.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub team_id: i64 }
    /// let query = User::query()
    ///     .join("teams", col("teams.id").eq(User::team_id))
    ///     .filter(col("teams.plan").eq("pro"));
    /// ```
    pub fn join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.map(|query| query.join(table, on))
    }

    /// `LEFT JOIN`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// let without_orders = User::query()
    ///     .left_join("orders", col("orders.user_id").eq(User::id))
    ///     .filter(col("orders.id").is_null());
    /// ```
    pub fn left_join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.map(|query| query.left_join(table, on))
    }

    /// `LEFT OUTER JOIN`, the same as [`ModelQueryBuilder::left_join()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// let query = User::query().left_outer_join("orders", col("orders.user_id").eq(User::id));
    /// ```
    pub fn left_outer_join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.map(|query| query.left_outer_join(table, on))
    }

    /// `RIGHT JOIN`. A row of the table without a row of the model is no model: count or
    /// pluck these, since `find_many()` fails on one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// let orders = User::query().right_join("orders", col("orders.user_id").eq(User::id));
    /// ```
    pub fn right_join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.map(|query| query.right_join(table, on))
    }

    /// `RIGHT OUTER JOIN`, the same as [`ModelQueryBuilder::right_join()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// let orders = User::query().right_outer_join("orders", col("orders.user_id").eq(User::id));
    /// ```
    pub fn right_outer_join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.map(|query| query.right_outer_join(table, on))
    }

    /// `FULL OUTER JOIN`: the rows of both, with or without a match. As in
    /// [`ModelQueryBuilder::right_join()`], a row without the model is no model.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// let both = User::query().full_outer_join("orders", col("orders.user_id").eq(User::id));
    /// ```
    pub fn full_outer_join(self, table: impl Into<String>, on: impl Into<Condition>) -> Self {
        self.map(|query| query.full_outer_join(table, on))
    }

    /// `CROSS JOIN`: each row of the model with each row of the table.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// let query = User::query().cross_join("plans").filter(col("plans.name").eq("pro"));
    /// ```
    pub fn cross_join(self, table: impl Into<String>) -> Self {
        self.map(|query| query.cross_join(table))
    }

    /// A join written in SQL, with a `?` for each value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// let query = User::query()
    ///     .join_raw(raw("JOIN teams ON teams.id = users.team_id AND teams.plan = ?").bind("pro"));
    /// ```
    pub fn join_raw(self, sql: impl Into<RawExpr>) -> Self {
        self.map(|query| query.join_raw(sql))
    }

    /// Keep the rows where one of the columns has each word of the text, as
    /// [`QueryBuilder::search()`]. An empty text keeps every row.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub name: String, pub email: String }
    /// let query = User::query().search([User::name, User::email], "ana");
    /// ```
    pub fn search<I>(self, fields: I, text: impl AsRef<str>) -> Self
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        self.map(|query| query.search(fields, text))
    }

    /// Ignore the accents in the last `search()`, with the extension `unaccent` of
    /// PostgreSQL.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub name: String }
    /// let query = User::query().search([User::name], "jose").unaccent(); // finds José
    /// ```
    pub fn unaccent(self) -> Self {
        self.map(QueryBuilder::unaccent)
    }

    /// Order by the column, the lowest first. Many calls order by the first, then the next.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub name: String }
    /// let query = User::query().order_by(User::name).order_by(User::id);
    /// ```
    pub fn order_by(self, column: impl Into<Ordered>) -> Self {
        self.map(|query| query.order_by(column))
    }

    /// Order by the column, the highest first.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Post { pub id: i64, pub votes: i64 }
    /// let query = Post::query().order_by_desc(Post::votes);
    /// ```
    pub fn order_by_desc(self, column: impl Into<Ordered>) -> Self {
        self.map(|query| query.order_by_desc(column))
    }

    /// Order by SQL, with a `?` for each value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// let query = User::query().order_by_raw(raw("random()"));
    /// ```
    pub fn order_by_raw(self, sql: impl Into<RawExpr>) -> Self {
        self.map(|query| query.order_by_raw(sql))
    }

    /// The newest first, by the column.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Post { pub id: i64 }
    /// let query = Post::query().latest(Post::id);
    /// ```
    pub fn latest(self, column: impl Into<String>) -> Self {
        self.map(|query| query.latest(column))
    }

    /// The oldest first, by the column.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Post { pub id: i64 }
    /// let query = Post::query().oldest(Post::id);
    /// ```
    pub fn oldest(self, column: impl Into<String>) -> Self {
        self.map(|query| query.oldest(column))
    }

    /// The rows whose column of the last order is `NULL` come first.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Task { pub id: i64, pub due_at: Option<i64> }
    /// let query = Task::query().order_by(Task::due_at).nulls_first();
    /// ```
    pub fn nulls_first(self) -> Self {
        self.map(QueryBuilder::nulls_first)
    }

    /// The rows whose column of the last order is `NULL` come last.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Task { pub id: i64, pub due_at: Option<i64> }
    /// let query = Task::query().order_by_desc(Task::due_at).nulls_last();
    /// ```
    pub fn nulls_last(self) -> Self {
        self.map(QueryBuilder::nulls_last)
    }

    /// At most this many rows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// let query = User::query().limit(10);
    /// ```
    pub fn limit(self, limit: u64) -> Self {
        self.map(|query| query.limit(limit))
    }

    /// Skip this many rows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// let query = User::query().order_by(User::id).offset(20).limit(10);
    /// ```
    pub fn offset(self, offset: u64) -> Self {
        self.map(|query| query.offset(offset))
    }

    /// Change the query only when the condition is true.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub verified: bool }
    /// let only_verified = true;
    /// let query = User::query().when(only_verified, |query| query.filter(User::verified.eq(true)));
    /// ```
    pub fn when(self, condition: bool, change: impl FnOnce(Self) -> Self) -> Self {
        if condition { change(self) } else { self }
    }

    /// Change the query only when there is a value, which the function receives.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// let per_page: Option<u64> = Some(25);
    /// let query = User::query().when_some(per_page, |query, limit| query.limit(limit));
    /// ```
    pub fn when_some<T>(self, value: Option<T>, change: impl FnOnce(Self, T) -> Self) -> Self {
        match value {
            Some(value) => change(self, value),
            None => self,
        }
    }
}
