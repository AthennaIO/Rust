//! The reads of the query of a model that return models, or one of their columns.

use std::future::Future;

use serde::de::DeserializeOwned;

use super::{Model, ModelColumn, ModelQueryBuilder};
use crate::{DatabaseError, QueryBuilder};

impl<M: Model> ModelQueryBuilder<M> {
    /// The query that every read runs.
    pub(super) fn prepared(self) -> QueryBuilder {
        self.query
    }

    /// The query of a read of models: the columns of the model, with their table.
    pub(super) fn rows(self) -> QueryBuilder {
        self.prepared().select(M::META.columns.iter().copied())
    }

    /// The first model that matches, or `None`.
    ///
    /// # Errors
    ///
    /// The error of the database, or a row whose column does not convert to its field.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub email: String }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let user = User::query().filter(User::email.eq("ana@example.com")).find().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn find(self) -> Result<Option<M>, DatabaseError> {
        self.rows().find().await?.map(super::load).transpose()
    }

    /// The first model that matches, or [`DatabaseError::ModelNotFound`]: a 404 in a request,
    /// whose message names the model and never the condition.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::ModelNotFound`] when no row matches, or as [`ModelQueryBuilder::find()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64 }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let user = User::query().filter(User::id.eq(7)).find_or_fail().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn find_or_fail(self) -> Result<M, DatabaseError> {
        let connection = self.query.connection_name();

        self.find()
            .await?
            .ok_or_else(|| DatabaseError::ModelNotFound {
                model: M::META.name.into(),
                connection,
            })
    }

    /// The first model that matches, or what the function returns when none does.
    ///
    /// # Errors
    ///
    /// As [`ModelQueryBuilder::find()`], or the error of the function.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Plan { pub id: i64, pub name: String }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let plan = Plan::query()
    ///     .filter(Plan::name.eq("pro"))
    ///     .find_or(async || Plan::query().filter(Plan::name.eq("free")).find_or_fail().await)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn find_or<F, Fut>(self, otherwise: F) -> Result<M, DatabaseError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<M, DatabaseError>>,
    {
        match self.find().await? {
            Some(model) => Ok(model),
            None => otherwise().await,
        }
    }

    /// Every model that matches.
    ///
    /// # Errors
    ///
    /// As [`ModelQueryBuilder::find()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub age: i32 }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let adults = User::query().filter(User::age.ge(18)).find_many().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn find_many(self) -> Result<Vec<M>, DatabaseError> {
        super::hydrate(self.rows().find_many().await?)
    }

    /// Whether a row matches.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub email: String }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let taken = User::query().filter(User::email.eq("ana@example.com")).exists().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn exists(self) -> Result<bool, DatabaseError> {
        self.prepared().exists().await
    }

    /// One column of the first row, of the type of its field, or `None` when no row
    /// matches. A column of `Option<T>` gives `Option<Option<T>>`.
    ///
    /// # Errors
    ///
    /// The error of the database, or a value that does not convert.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub email: String }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let email: Option<String> = User::query().filter(User::id.eq(7)).pluck(User::email).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn pluck<T: DeserializeOwned>(
        self,
        column: ModelColumn<M, T>,
    ) -> Result<Option<T>, DatabaseError> {
        self.prepared().pluck(column).await
    }

    /// One column of every row that matches, of the type of its field.
    ///
    /// # Errors
    ///
    /// As [`ModelQueryBuilder::pluck()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Post { pub id: i64, pub title: String, pub featured: bool }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let titles = Post::query().filter(Post::featured.eq(true)).pluck_many(Post::title).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn pluck_many<T: DeserializeOwned>(
        self,
        column: ModelColumn<M, T>,
    ) -> Result<Vec<T>, DatabaseError> {
        self.prepared().pluck_many(column).await
    }
}
