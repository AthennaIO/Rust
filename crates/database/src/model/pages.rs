//! The aggregates, the pages and the chunks of the query of a model.

use athenna_common::stream::BoxStream;
use serde::de::DeserializeOwned;

use super::{Model, ModelQueryBuilder, hydrate};
use crate::query::lazy;
use crate::{CursorPaginate, DatabaseError, Paginate};

impl<M: Model> ModelQueryBuilder<M> {
    /// How many rows match.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub active: bool }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let active = User::query().filter(User::active.eq(true)).count().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn count(self) -> Result<u64, DatabaseError> {
        self.prepared().count().await
    }

    /// How many rows have a value in the column, which is not `NULL`.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub phone: Option<String> }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let with_phone = User::query().count_column(User::phone).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn count_column(self, column: impl Into<String>) -> Result<u64, DatabaseError> {
        self.prepared().count_column(column).await
    }

    /// How many different values the column has, without `NULL`.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Order { pub id: i64, pub customer_id: i64 }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let customers = Order::query().count_distinct(Order::customer_id).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn count_distinct(self, column: impl Into<String>) -> Result<u64, DatabaseError> {
        self.prepared().count_distinct(column).await
    }

    /// The average of the column, or `None` when no row has a value.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub age: i32 }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let age = User::query().avg(User::age).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn avg(self, column: impl Into<String>) -> Result<Option<f64>, DatabaseError> {
        self.prepared().avg(column).await
    }

    /// The average of the different values of the column, or `None` when no row has one.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Product { pub id: i64, pub price: i64 }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let price = Product::query().avg_distinct(Product::price).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn avg_distinct(
        self,
        column: impl Into<String>,
    ) -> Result<Option<f64>, DatabaseError> {
        self.prepared().avg_distinct(column).await
    }

    /// The sum of the column, or `None` when no row has a value. PostgreSQL sums an `int` as
    /// a `bigint` and a `bigint` as a `numeric`, which is a text with every digit.
    ///
    /// # Errors
    ///
    /// The error of the database, or a sum that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Order { pub id: i64, pub quantity: i32 }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let sold: Option<i64> = Order::query().sum(Order::quantity).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn sum<T: DeserializeOwned>(
        self,
        column: impl Into<String>,
    ) -> Result<Option<T>, DatabaseError> {
        self.prepared().sum(column).await
    }

    /// The sum of the different values of the column, or `None` when no row has one.
    ///
    /// # Errors
    ///
    /// As [`ModelQueryBuilder::sum()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Product { pub id: i64, pub price: i32 }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let prices: Option<i64> = Product::query().sum_distinct(Product::price).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn sum_distinct<T: DeserializeOwned>(
        self,
        column: impl Into<String>,
    ) -> Result<Option<T>, DatabaseError> {
        self.prepared().sum_distinct(column).await
    }

    /// The lowest value of the column, or `None` when no row has one.
    ///
    /// # Errors
    ///
    /// The error of the database, or a value that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub age: i32 }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let youngest: Option<i32> = User::query().min(User::age).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn min<T: DeserializeOwned>(
        self,
        column: impl Into<String>,
    ) -> Result<Option<T>, DatabaseError> {
        self.prepared().min(column).await
    }

    /// The highest value of the column, or `None` when no row has one.
    ///
    /// # Errors
    ///
    /// As [`ModelQueryBuilder::min()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub age: i32 }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let oldest: Option<i32> = User::query().max(User::age).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn max<T: DeserializeOwned>(
        self,
        column: impl Into<String>,
    ) -> Result<Option<T>, DatabaseError> {
        self.prepared().max(column).await
    }

    /// One page of the models, from 0, as [`QueryBuilder::paginate()`](crate::QueryBuilder):
    /// await it for a [`PaginatedResponse`](athenna_common::PaginatedResponse).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub name: String }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let page = User::query().order_by(User::name).paginate(0, 20).resource_url("/users").await?;
    ///
    /// println!("{} of {:?} users", page.meta.item_count, page.meta.total_items);
    /// # Ok(())
    /// # }
    /// ```
    pub fn paginate(self, page: u64, limit: u64) -> Paginate<M> {
        Paginate::new(self.rows(), page, limit, hydrate::<M>)
    }

    /// One page of the models after a cursor, as
    /// [`QueryBuilder::cursor_paginate()`](crate::QueryBuilder): the order must end with a
    /// unique column, as the key.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Post { pub id: i64, pub votes: i64 }
    /// # async fn example(cursor: Option<String>) -> Result<(), DatabaseError> {
    /// let page = Post::query()
    ///     .order_by_desc(Post::votes)
    ///     .order_by_desc(Post::id)
    ///     .cursor_paginate(20)
    ///     .cursor(cursor)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn cursor_paginate(self, limit: u64) -> CursorPaginate<M> {
        CursorPaginate::new(self.rows(), limit, hydrate::<M>)
    }

    /// The models in groups of `size`, from the lowest key to the highest, one query for
    /// each group, as [`QueryBuilder::chunk_by_id()`](crate::QueryBuilder).
    ///
    /// # Errors
    ///
    /// Each group is the error of the database or of the query, or
    /// [`DatabaseError::InvalidSql`] with a size of 0.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub active: bool }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut chunks = User::query().filter(User::active.eq(false)).chunk_by_id(100);
    ///
    /// while let Some(users) = chunks.try_next().await? {
    ///     println!("{} users", users.len());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn chunk_by_id(self, size: u64) -> BoxStream<'static, Result<Vec<M>, DatabaseError>> {
        self.rows()
            .chunks(size, M::META.qualified_key(), false, hydrate::<M>)
    }

    /// [`ModelQueryBuilder::chunk_by_id()`], from the highest key to the lowest.
    ///
    /// # Errors
    ///
    /// As [`ModelQueryBuilder::chunk_by_id()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Order { pub id: i64 }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut chunks = Order::query().chunk_by_id_desc(500);
    ///
    /// while let Some(orders) = chunks.try_next().await? {
    ///     println!("{} orders", orders.len());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn chunk_by_id_desc(self, size: u64) -> BoxStream<'static, Result<Vec<M>, DatabaseError>> {
        self.rows()
            .chunks(size, M::META.qualified_key(), true, hydrate::<M>)
    }

    /// The models one at a time, read in groups of `size`, from the lowest key to the
    /// highest.
    ///
    /// # Errors
    ///
    /// As [`ModelQueryBuilder::chunk_by_id()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub email: String }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut users = User::query().lazy_by_id(100);
    ///
    /// while let Some(user) = users.try_next().await? {
    ///     println!("{}", user.email);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn lazy_by_id(self, size: u64) -> BoxStream<'static, Result<M, DatabaseError>> {
        lazy(self.chunk_by_id(size))
    }

    /// [`ModelQueryBuilder::lazy_by_id()`], from the highest key to the lowest.
    ///
    /// # Errors
    ///
    /// As [`ModelQueryBuilder::chunk_by_id()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Order { pub id: i64 }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut orders = Order::query().lazy_by_id_desc(500);
    ///
    /// while let Some(order) = orders.try_next().await? {
    ///     println!("{}", order.id);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn lazy_by_id_desc(self, size: u64) -> BoxStream<'static, Result<M, DatabaseError>> {
        lazy(self.chunk_by_id_desc(size))
    }
}
