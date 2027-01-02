//! The pages of a query: `paginate()` and `cursor_paginate()`, and the streams of
//! `chunk_by_id()` and `lazy_by_id()`.

use std::fmt;
use std::future::{Future, IntoFuture};
use std::pin::Pin;

use athenna_common::stream::{self, BoxStream, StreamExt as _, TryStreamExt as _};
use athenna_common::{CursorPaginatedResponse, PaginatedResponse, PaginationOptions};
use athenna_config::Config;
use base64::Engine as _;
use base64::alphabet::URL_SAFE;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value as Json};

use super::condition::{Cond, Expr, Op};
use super::{Order, OrderBy, Query, QueryBuilder, Selection, output_of};
use crate::raw::Target;
use crate::{DatabaseConfig, DatabaseError, Record, Value};

/// The most rows that PostgreSQL reads in one query, as `LIMIT` is a `bigint`.
const MAX_ROWS: u64 = i64::MAX as u64;

/// URL-safe base64 without `=`, as in a link; a cursor with `=` reads too.
const CURSOR: GeneralPurpose = GeneralPurpose::new(
    &URL_SAFE,
    GeneralPurposeConfig::new()
        .with_encode_padding(false)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// The key of a cursor that says its direction, as Laravel writes it.
const POINTS_TO_NEXT: &str = "_pointsToNextItems";

/// How the rows of a page become its items.
pub(crate) type Decode<T> = fn(Vec<Record>) -> Result<Vec<T>, DatabaseError>;

fn records(rows: Vec<Record>) -> Result<Vec<Record>, DatabaseError> {
    Ok(rows)
}

fn decoded<T: DeserializeOwned>(rows: Vec<Record>) -> Result<Vec<T>, DatabaseError> {
    rows.iter().map(Record::deserialize).collect()
}

impl QueryBuilder {
    /// One page of the rows, with how many rows and pages there are, and links to the
    /// others, as a [`PaginatedResponse`]. The pages start at 0. The page replaces the
    /// `limit()` and the `offset()` of the query. The rows are counted at the same time, on
    /// another connection, or one after the other, in a transaction.
    ///
    /// A limit of 0 is 1, and one above `database.max_limit` (10,000) is the maximum, since a
    /// client may send it: call `.trusted()` for a limit that the code chose.
    /// `.resource_url()` is the address of the links, `/` without it, and
    /// `.without_total()` counts nothing.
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
    /// let page = Database::table("users")
    ///     .order_by("name")
    ///     .paginate(0, 20)
    ///     .resource_url("/users")
    ///     .await?;
    ///
    /// println!("{} of {:?} users", page.meta.item_count, page.meta.total_items);
    /// # Ok(())
    /// # }
    /// ```
    pub fn paginate(self, page: u64, limit: u64) -> Paginate<Record> {
        Paginate::new(self, page, limit, records)
    }

    /// [`QueryBuilder::paginate()`], with each row decoded.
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
    /// let page = Database::table("users").order_by("name").paginate_as::<User>(2, 20).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn paginate_as<T: DeserializeOwned>(self, page: u64, limit: u64) -> Paginate<T> {
        Paginate::new(self, page, limit, decoded::<T>)
    }

    /// One page of the rows after a cursor, or before it, as a [`CursorPaginatedResponse`]:
    /// fast on a big table, and a row added while a client reads the pages never moves
    /// them. `.cursor()` gives the cursor that the last page returned, or `None` for the
    /// first page; a text that is not a cursor of this order, or one whose values the
    /// database refuses, gives the first page too, and never ends a transaction.
    ///
    /// The `order_by()` says where a row is: columns, or aliases of `select()`, of numbers,
    /// texts, dates or uuids that are never `NULL`, the last one unique, as
    /// `order_by_desc("created_at").order_by_desc("id")`.
    /// The rows are counted as with [`QueryBuilder::paginate()`], and so is the limit.
    ///
    /// A cursor is not signed: a client may write one, so the filters of the query choose
    /// which rows a client sees, never the cursor. With a lock, the row after the page is
    /// locked too.
    ///
    /// # Errors
    ///
    /// The error of the database, [`DatabaseError::InvalidSql`] without an order, with an
    /// order of `nulls_first()`, `nulls_last()`, raw SQL, a JSON path, a search or a name
    /// that `select_raw()` gives with `AS`, or when a row has `NULL`, a list or JSON in a
    /// column of the order.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example(cursor: Option<String>) -> Result<(), DatabaseError> {
    /// let page = Database::table("posts")
    ///     .order_by_desc("created_at")
    ///     .order_by_desc("id")
    ///     .cursor_paginate(20)
    ///     .cursor(cursor)
    ///     .resource_url("/posts")
    ///     .await?;
    ///
    /// println!("next: {:?}", page.meta.next_cursor);
    /// # Ok(())
    /// # }
    /// ```
    pub fn cursor_paginate(self, limit: u64) -> CursorPaginate<Record> {
        CursorPaginate::new(self, limit, records)
    }

    /// [`QueryBuilder::cursor_paginate()`], with each row decoded.
    ///
    /// # Errors
    ///
    /// As [`QueryBuilder::cursor_paginate()`], or a row that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct Post {
    ///     id: i64,
    ///     title: String,
    /// }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let page = Database::table("posts").order_by("id").cursor_paginate_as::<Post>(20).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn cursor_paginate_as<T: DeserializeOwned>(self, limit: u64) -> CursorPaginate<T> {
        CursorPaginate::new(self, limit, decoded::<T>)
    }

    /// The rows in groups of `size`, by the order of a key that is unique and never `NULL`,
    /// as `id`: each group starts after the last key of the one before it, so a loop may
    /// change or delete the rows that it reads. The `limit()` of the query caps the rows,
    /// and its `offset()` skips rows before the first group.
    ///
    /// # Errors
    ///
    /// Each group is the error of the database, of the query, [`DatabaseError::InvalidSql`]
    /// with a size of 0, or a key that is `NULL`, raw SQL, a JSON path or a name that
    /// `select_raw()` gives with `AS`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut chunks = Database::table("users").filter(col("active").eq(false)).chunk_by_id(100, "id");
    ///
    /// while let Some(users) = chunks.try_next().await? {
    ///     println!("{} users", users.len());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn chunk_by_id(
        self,
        size: u64,
        key: impl Into<String>,
    ) -> BoxStream<'static, Result<Vec<Record>, DatabaseError>> {
        self.chunks(size, key.into(), false, records)
    }

    /// [`QueryBuilder::chunk_by_id()`], from the highest key to the lowest.
    ///
    /// # Errors
    ///
    /// As [`QueryBuilder::chunk_by_id()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut chunks = Database::table("orders").chunk_by_id_desc(500, "id");
    ///
    /// while let Some(orders) = chunks.try_next().await? {
    ///     println!("{} orders", orders.len());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn chunk_by_id_desc(
        self,
        size: u64,
        key: impl Into<String>,
    ) -> BoxStream<'static, Result<Vec<Record>, DatabaseError>> {
        self.chunks(size, key.into(), true, records)
    }

    /// [`QueryBuilder::chunk_by_id()`], with each row decoded.
    ///
    /// # Errors
    ///
    /// As [`QueryBuilder::chunk_by_id()`], or a row that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// use athenna_database::prelude::*;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct User {
    ///     id: i64,
    ///     email: String,
    /// }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut chunks = Database::table("users").chunk_by_id_as::<User>(100, "id");
    ///
    /// while let Some(users) = chunks.try_next().await? {
    ///     println!("{} users", users.len());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn chunk_by_id_as<T: DeserializeOwned + Send + 'static>(
        self,
        size: u64,
        key: impl Into<String>,
    ) -> BoxStream<'static, Result<Vec<T>, DatabaseError>> {
        self.chunks(size, key.into(), false, decoded::<T>)
    }

    /// [`QueryBuilder::chunk_by_id_desc()`], with each row decoded.
    ///
    /// # Errors
    ///
    /// As [`QueryBuilder::chunk_by_id()`], or a row that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// use athenna_database::prelude::*;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct Order {
    ///     id: i64,
    /// }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut chunks = Database::table("orders").chunk_by_id_desc_as::<Order>(500, "id");
    ///
    /// while let Some(orders) = chunks.try_next().await? {
    ///     println!("{} orders", orders.len());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn chunk_by_id_desc_as<T: DeserializeOwned + Send + 'static>(
        self,
        size: u64,
        key: impl Into<String>,
    ) -> BoxStream<'static, Result<Vec<T>, DatabaseError>> {
        self.chunks(size, key.into(), true, decoded::<T>)
    }

    /// The rows one by one, read in groups of `size` as with
    /// [`QueryBuilder::chunk_by_id()`]: a loop over a table of any size, with one group in
    /// memory at a time.
    ///
    /// # Errors
    ///
    /// As [`QueryBuilder::chunk_by_id()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut users = Database::table("users").lazy_by_id(100, "id");
    ///
    /// while let Some(user) = users.try_next().await? {
    ///     println!("{}", user["email"]);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn lazy_by_id(
        self,
        size: u64,
        key: impl Into<String>,
    ) -> BoxStream<'static, Result<Record, DatabaseError>> {
        lazy(self.chunks(size, key.into(), false, records))
    }

    /// [`QueryBuilder::lazy_by_id()`], from the highest key to the lowest.
    ///
    /// # Errors
    ///
    /// As [`QueryBuilder::chunk_by_id()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut orders = Database::table("orders").lazy_by_id_desc(100, "id");
    ///
    /// while let Some(order) = orders.try_next().await? {
    ///     println!("{}", order["id"]);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn lazy_by_id_desc(
        self,
        size: u64,
        key: impl Into<String>,
    ) -> BoxStream<'static, Result<Record, DatabaseError>> {
        lazy(self.chunks(size, key.into(), true, records))
    }

    /// [`QueryBuilder::lazy_by_id()`], with each row decoded.
    ///
    /// # Errors
    ///
    /// As [`QueryBuilder::chunk_by_id()`], or a row that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// use athenna_database::prelude::*;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct User {
    ///     id: i64,
    ///     email: String,
    /// }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut users = Database::table("users").lazy_by_id_as::<User>(100, "id");
    ///
    /// while let Some(user) = users.try_next().await? {
    ///     println!("{}", user.email);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn lazy_by_id_as<T: DeserializeOwned + Send + 'static>(
        self,
        size: u64,
        key: impl Into<String>,
    ) -> BoxStream<'static, Result<T, DatabaseError>> {
        lazy(self.chunks(size, key.into(), false, decoded::<T>))
    }

    /// [`QueryBuilder::lazy_by_id_desc()`], with each row decoded.
    ///
    /// # Errors
    ///
    /// As [`QueryBuilder::chunk_by_id()`], or a row that does not decode into `T`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::stream::TryStreamExt;
    /// use athenna_database::prelude::*;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct Order {
    ///     id: i64,
    /// }
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let mut orders = Database::table("orders").lazy_by_id_desc_as::<Order>(100, "id");
    ///
    /// while let Some(order) = orders.try_next().await? {
    ///     println!("{}", order.id);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn lazy_by_id_desc_as<T: DeserializeOwned + Send + 'static>(
        self,
        size: u64,
        key: impl Into<String>,
    ) -> BoxStream<'static, Result<T, DatabaseError>> {
        lazy(self.chunks(size, key.into(), true, decoded::<T>))
    }

    /// The groups of `chunk_by_id()` and its forms.
    pub(crate) fn chunks<T: Send + 'static>(
        mut self,
        size: u64,
        key: String,
        descending: bool,
        decode: Decode<T>,
    ) -> BoxStream<'static, Result<Vec<T>, DatabaseError>> {
        self.query.orders = vec![Order {
            by: OrderBy::Column(key),
            descending,
            nulls: None,
        }];

        let mut remaining = self.query.limit.take();
        let mut offset = self.query.offset.take();
        let keys = match self.ready() {
            Err(error) => Err(error),
            Ok(()) if size == 0 => Err(invalid("`chunk_by_id()` takes a size of at least 1")),
            Ok(()) => keys(&self.query, "chunk_by_id"),
        };

        Box::pin(stream::try_stream! {
            let keys = keys?;
            let mut after: Option<Vec<Json>> = None;

            loop {
                let size = remaining.map_or(size, |remaining| remaining.min(size)).min(MAX_ROWS);

                if size == 0 {
                    break;
                }

                let mut query = self.clone();

                query.query.offset = offset.take().filter(|offset| *offset > 0);

                let rows = query.keyed(&keys, after.as_deref(), false, size).await?;
                let read = rows.len() as u64;

                remaining = remaining.map(|remaining| remaining.saturating_sub(read));

                let Some((_, last)) = rows.last() else {
                    break;
                };

                after = Some(last.clone());
                yield decode(rows.into_iter().map(|(row, _)| row).collect())?;

                if read < size {
                    break;
                }
            }
        })
    }

    /// The first mistake of the building, or of the connection: a page that skips its
    /// query returns it too.
    fn ready(&self) -> Result<(), DatabaseError> {
        match (&self.error, &self.target) {
            (Some(error), _) | (None, Target::Connection(Err(error))) => Err(error.clone()),
            _ => Ok(()),
        }
    }

    /// Whether two statements of the query may run at the same time, on two connections of
    /// the pool.
    fn on_pool(&self) -> bool {
        matches!(&self.target, Target::Connection(Ok(connection)) if connection.on_pool())
    }

    /// How many rows the pages have: without the limit, the offset, the order and the lock
    /// of the query, whose rows would all be locked.
    async fn total(mut self) -> Result<u64, DatabaseError> {
        self.query.limit = None;
        self.query.offset = None;
        self.query.orders.clear();
        self.query.lock = None;

        self.count().await
    }

    /// The rows of a page of `paginate()`.
    async fn page_rows(mut self, limit: u64, offset: u64) -> Result<Vec<Record>, DatabaseError> {
        self.query.limit = Some(limit);
        self.query.offset = (offset > 0).then_some(offset);

        self.fetch().await
    }

    /// At most `limit` rows after the values of the keys, or before them, in the order of
    /// the keys, each with the values of its keys.
    async fn keyed(
        mut self,
        keys: &[Key],
        after: Option<&[Json]>,
        backwards: bool,
        limit: u64,
    ) -> Result<Vec<(Record, Vec<Json>)>, DatabaseError> {
        if let Some(values) = after {
            let values: Vec<Value> = values
                .iter()
                .map(Value::from_serialize)
                .collect::<Result<_, _>>()?;
            let condition = past(keys, &values, backwards);

            // A name of the order may be an aggregate, which `WHERE` never sees.
            let aggregated = keys
                .iter()
                .any(|key| matches!(key.expr, Expr::Aggregate { .. }));

            if self.query.groups.is_empty() && !aggregated {
                self.query.conditions.push(condition);
            } else {
                self.query.having.push(condition);
            }
        }

        self.query.orders = keys
            .iter()
            .map(|key| Order {
                by: OrderBy::Column(key.name.clone()),
                descending: key.descending != backwards,
                nulls: None,
            })
            .collect();

        // The values of the keys come in private columns: a name of two tables, as `id` of
        // a join, or an alias read the right one.
        if self.query.columns.is_empty() {
            self.query.columns.push(Selection::Column("*".into()));
        }

        for (index, key) in keys.iter().enumerate() {
            self.query.columns.push(Selection::Expr {
                expr: key.expr.clone(),
                alias: Some(private(index)),
            });
        }

        self.query.limit = Some(limit);

        let rows = self.fetch().await?;

        rows.into_iter()
            .map(|mut row| {
                let values = keys
                    .iter()
                    .enumerate()
                    .map(|(index, key)| key_value(&mut row, index, key))
                    .collect::<Result<_, _>>()?;

                Ok((row, values))
            })
            .collect()
    }
}

/// The value of a key in a row, taken out of its private column: a number, a text or a
/// `bool`, which a cursor gives back as it was.
fn key_value(row: &mut Record, index: usize, key: &Key) -> Result<Json, DatabaseError> {
    match row.remove(&private(index)) {
        Some(value @ (Json::Bool(_) | Json::Number(_) | Json::String(_))) => Ok(value),
        Some(Json::Array(_) | Json::Object(_)) => Err(invalid(&format!(
            "a row has a list or JSON in `{}`, which a page can't compare: order by columns \
             of numbers, texts, dates or uuids",
            key.name
        ))),
        _ => Err(invalid(&format!(
            "a row has `NULL` in `{}`, which a page can't place: order by columns that are \
             never `NULL`",
            key.name
        ))),
    }
}

/// The rows of the groups, one by one.
pub(crate) fn lazy<T: Send + 'static>(
    chunks: BoxStream<'static, Result<Vec<T>, DatabaseError>>,
) -> BoxStream<'static, Result<T, DatabaseError>> {
    chunks
        .map_ok(|rows| stream::iter(rows.into_iter().map(Ok)))
        .try_flatten()
        .boxed()
}

/// A page of a query, from [`QueryBuilder::paginate()`]: await it to read the page and count
/// the rows.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
///
/// # async fn example(page: u64) -> Result<(), DatabaseError> {
/// let users = Database::table("users")
///     .order_by("id")
///     .paginate(page, 50)
///     .resource_url("https://example.com/users")
///     .without_total()
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a page does nothing until it is awaited"]
pub struct Paginate<T = Record> {
    query: QueryBuilder,
    page: u64,
    limit: u64,
    resource_url: String,
    trusted: bool,
    total: bool,
    decode: Decode<T>,
}

impl<T> fmt::Debug for Paginate<T> {
    /// The query, the page and the limit, never the values of the query.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Paginate")
            .field("query", &self.query)
            .field("page", &self.page)
            .field("limit", &self.limit)
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

impl<T> Paginate<T> {
    pub(crate) fn new(query: QueryBuilder, page: u64, limit: u64, decode: Decode<T>) -> Self {
        Self {
            query,
            page,
            limit,
            resource_url: "/".into(),
            trusted: false,
            total: true,
            decode,
        }
    }

    /// The address of the list, for the links, as `/users` or `https://example.com/users`.
    /// It is `/` without it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let page = Database::table("users").paginate(1, 10).resource_url("/users").await?;
    ///
    /// assert_eq!(page.links.first, "/users?limit=10");
    /// # Ok(())
    /// # }
    /// ```
    pub fn resource_url(mut self, url: impl Into<String>) -> Self {
        self.resource_url = url.into();
        self
    }

    /// Take the limit as it is, above `database.max_limit`, for a limit that the code
    /// chose, never one that a client sent.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let page = Database::table("events").order_by("id").paginate(0, 50_000).trusted().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn trusted(mut self) -> Self {
        self.trusted = true;
        self
    }

    /// Count nothing, for a table too big to count: the page reads one row more, to know
    /// whether another page comes, and its totals and `last` link are `None`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let page = Database::table("events").order_by("id").paginate(3, 100).without_total().await?;
    ///
    /// assert_eq!(page.meta.total_items, None);
    /// # Ok(())
    /// # }
    /// ```
    pub fn without_total(mut self) -> Self {
        self.total = false;
        self
    }
}

impl<T: Send + 'static> IntoFuture for Paginate<T> {
    type Output = Result<PaginatedResponse<T>, DatabaseError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            self.query.ready()?;

            let limit = page_size(self.limit, self.trusted);
            let options = PaginationOptions {
                page: self.page,
                limit,
                resource_url: self.resource_url,
            };
            // A page past the rows that PostgreSQL reads has none.
            let offset = self
                .page
                .checked_mul(limit)
                .filter(|offset| *offset <= MAX_ROWS);
            let page = |query: QueryBuilder, limit: u64| async move {
                match offset {
                    Some(offset) => query.page_rows(limit, offset).await,
                    None => Ok(Vec::new()),
                }
            };

            if !self.total {
                let (rows, more) = trim(page(self.query, limit + 1).await?, limit);

                return Ok(PaginatedResponse::without_total(
                    (self.decode)(rows)?,
                    more,
                    &options,
                ));
            }

            let together = self.query.on_pool();
            let (total, rows) = both(
                self.query.clone().total(),
                page(self.query, limit),
                together,
            )
            .await?;

            Ok(PaginatedResponse::new(
                (self.decode)(rows)?,
                total,
                &options,
            ))
        })
    }
}

/// A page of a query after a cursor, from [`QueryBuilder::cursor_paginate()`]: await it to
/// read the page and count the rows.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
///
/// # async fn example(cursor: Option<String>) -> Result<(), DatabaseError> {
/// let posts = Database::table("posts")
///     .order_by_desc("id")
///     .cursor_paginate(20)
///     .cursor(cursor)
///     .without_total()
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a page does nothing until it is awaited"]
pub struct CursorPaginate<T = Record> {
    query: QueryBuilder,
    limit: u64,
    cursor: Option<String>,
    resource_url: String,
    trusted: bool,
    total: bool,
    decode: Decode<T>,
}

impl<T> fmt::Debug for CursorPaginate<T> {
    /// The query and the limit, never the values of the query or the cursor.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CursorPaginate")
            .field("query", &self.query)
            .field("limit", &self.limit)
            .field("cursor", &self.cursor.is_some())
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

impl<T> CursorPaginate<T> {
    pub(crate) fn new(query: QueryBuilder, limit: u64, decode: Decode<T>) -> Self {
        Self {
            query,
            limit,
            cursor: None,
            resource_url: "/".into(),
            trusted: false,
            total: true,
            decode,
        }
    }

    /// The cursor of the page, as `next_cursor` or `previous_cursor` of the page before, or
    /// `None` for the first page, as a cursor of the query string that a client may leave
    /// out.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let first = Database::table("posts").order_by("id").cursor_paginate(20).await?;
    /// let second = Database::table("posts")
    ///     .order_by("id")
    ///     .cursor_paginate(20)
    ///     .cursor(first.meta.next_cursor)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn cursor(mut self, cursor: Option<String>) -> Self {
        self.cursor = cursor;
        self
    }

    /// The address of the list, for the links, as `/posts`. It is `/` without it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let page = Database::table("posts").order_by("id").cursor_paginate(20).resource_url("/posts").await?;
    ///
    /// assert_eq!(page.links.first, "/posts?limit=20");
    /// # Ok(())
    /// # }
    /// ```
    pub fn resource_url(mut self, url: impl Into<String>) -> Self {
        self.resource_url = url.into();
        self
    }

    /// Take the limit as it is, above `database.max_limit`, for a limit that the code
    /// chose, never one that a client sent.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let page = Database::table("events").order_by("id").cursor_paginate(50_000).trusted().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn trusted(mut self) -> Self {
        self.trusted = true;
        self
    }

    /// Count nothing, for a table too big to count: its `total_items` is `None`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let page = Database::table("events").order_by("id").cursor_paginate(100).without_total().await?;
    ///
    /// assert_eq!(page.meta.total_items, None);
    /// # Ok(())
    /// # }
    /// ```
    pub fn without_total(mut self) -> Self {
        self.total = false;
        self
    }
}

impl<T: Send + 'static> IntoFuture for CursorPaginate<T> {
    type Output = Result<CursorPaginatedResponse<T>, DatabaseError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            self.query.ready()?;

            let limit = page_size(self.limit, self.trusted);
            let options = PaginationOptions {
                page: 0,
                limit,
                resource_url: self.resource_url,
            };
            let keys = keys(&self.query.query, "cursor_paginate")?;
            let cursor = self
                .cursor
                .as_deref()
                .and_then(|text| Cursor::decode(text, &keys));
            let together = self.query.on_pool();
            let counted = self.total.then(|| self.query.clone().total());
            let total = async move {
                match counted {
                    Some(total) => total.await.map(Some),
                    None => Ok(None),
                }
            };
            let (total, (rows, cursor, more)) =
                both(total, read_page(self.query, &keys, cursor, limit), together).await?;
            let backwards = cursor.as_ref().is_some_and(|cursor| !cursor.next);
            let edge = |values: &[Json], next: bool| Cursor::encode(&keys, values, next);
            let (previous, next) = match (rows.first(), rows.last()) {
                (Some((_, first)), Some((_, last))) => (
                    // A page after a cursor always has one before it; one before a cursor has
                    // one after it.
                    (cursor.is_some() && (!backwards || more)).then(|| edge(first, false)),
                    (backwards || more).then(|| edge(last, true)),
                ),
                _ => (None, None),
            };
            let items = (self.decode)(rows.into_iter().map(|(row, _)| row).collect())?;

            Ok(CursorPaginatedResponse::new(
                items, total, previous, next, &options,
            ))
        })
    }
}

/// The rows of a page after a cursor, in the order of the query, with the cursor it used
/// and whether more rows come in its direction.
async fn read_page(
    query: QueryBuilder,
    keys: &[Key],
    cursor: Option<Cursor>,
    limit: u64,
) -> Result<(Vec<(Record, Vec<Json>)>, Option<Cursor>, bool), DatabaseError> {
    let (rows, cursor) = match &cursor {
        None => (read(query, keys, None, limit).await?, None),
        Some(given) => {
            // A client wrote the cursor: in a transaction, the query runs in a savepoint, so a
            // value that PostgreSQL refuses never ends the transaction.
            let mut guarded = query.clone();

            guarded.guarded = true;

            match read(guarded, keys, Some(given), limit).await {
                Ok(rows) => (rows, cursor),
                // A value that does not fit its column: the first page.
                Err(error) if refused(&error) => (read(query, keys, None, limit).await?, None),
                Err(error) => return Err(error),
            }
        }
    };
    let (mut rows, more) = trim(rows, limit);

    if cursor.as_ref().is_some_and(|cursor| !cursor.next) {
        rows.reverse();
    }

    Ok((rows, cursor, more))
}

/// Whether the driver, or PostgreSQL, refused a value as one of its column, as a date out
/// of its range: the errors of data, of the class `22`.
fn refused(error: &DatabaseError) -> bool {
    match error {
        DatabaseError::InvalidValue { .. } => true,
        DatabaseError::Query {
            code: Some(code), ..
        } => code.starts_with("22"),
        _ => false,
    }
}

/// The rows of a page after a cursor, and the one after them, in its direction.
async fn read(
    query: QueryBuilder,
    keys: &[Key],
    cursor: Option<&Cursor>,
    limit: u64,
) -> Result<Vec<(Record, Vec<Json>)>, DatabaseError> {
    let backwards = cursor.is_some_and(|cursor| !cursor.next);
    let values = cursor.map(|cursor| cursor.values.as_slice());

    query.keyed(keys, values, backwards, limit + 1).await
}

/// A column of the order of a page, and what its condition compares.
struct Key {
    /// The name in the order and in the cursor, as `created_at` or `contact`.
    name: String,
    /// What the condition compares: the column, or what its alias selects.
    expr: Expr,
    descending: bool,
}

/// The keys of the order of the query, or why it can't page by them.
fn keys(query: &Query, method: &str) -> Result<Vec<Key>, DatabaseError> {
    if query.orders.is_empty() {
        return Err(invalid(&format!(
            "`{method}()` needs an `order_by()`, so each row has one place: end it with a \
             unique column, as `order_by(\"id\")`"
        )));
    }

    query
        .orders
        .iter()
        .map(|order| {
            if order.nulls.is_some() {
                return Err(invalid(&format!(
                    "`{method}()` can't order with `nulls_first()` or `nulls_last()`: a cursor \
                     can't place a `NULL`, so order by columns that are never `NULL`"
                )));
            }

            let OrderBy::Column(name) = &order.by else {
                return Err(invalid(&format!(
                    "`{method}()` orders by columns or aliases of `select()` only, as \
                     `order_by(\"created_at\")`"
                )));
            };
            let expr = compared(query, name, method)?;

            if let Expr::Column(column) = &expr
                && column.contains("->")
            {
                return Err(invalid(&format!(
                    "`{method}()` can't order by the JSON path `{column}`: order by a column"
                )));
            }

            Ok(Key {
                name: name.clone(),
                expr,
                descending: order.descending,
            })
        })
        .collect()
}

/// What a name of the order compares. PostgreSQL reads a name without a table as an alias
/// of `select()` first, and `WHERE` sees only the columns of the tables, so an alias
/// compares what it selects.
fn compared(query: &Query, name: &str, method: &str) -> Result<Expr, DatabaseError> {
    let selected = if name.contains('.') {
        None
    } else {
        query
            .columns
            .iter()
            .find_map(|selection| match output_of(selection) {
                Some((output, source)) if output == name => Some((selection, source)),
                _ => None,
            })
    };

    match selected {
        // `select_raw("coalesce(nickname, name) AS name, id")` names a column of the rows as
        // the name, which `WHERE` never sees.
        None if !name.contains('.')
            && query
                .columns
                .iter()
                .any(|selection| aliases(selection, name)) =>
        {
            Err(invalid(&format!(
                "`{method}()` can't tell whether `{name}` is a column of the table or of \
                 `select_raw()`: order by it with its table, as `users.{name}`, or by an alias \
                 of `select()`"
            )))
        }
        None => Ok(Expr::Column(name.into())),
        Some((_, Some(source))) => Ok(Expr::Column(source)),
        Some((
            Selection::Expr {
                expr: expr @ Expr::Aggregate { .. },
                ..
            },
            None,
        )) => Ok(expr.clone()),
        Some(_) => Err(invalid(&format!(
            "`{method}()` can't compare `{name}`, which raw SQL selects: order by a column"
        ))),
    }
}

/// Whether a raw selection names a column of the rows as `name`, with `AS name`.
fn aliases(selection: &Selection, name: &str) -> bool {
    let Selection::Raw(raw) = selection else {
        return false;
    };
    let words = raw
        .sql
        .as_str()
        .split(|char: char| !(char.is_alphanumeric() || char == '_' || char == '"'))
        .map(|word| word.trim_matches('"'))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();

    words
        .windows(2)
        .any(|pair| pair[0].eq_ignore_ascii_case("as") && pair[1].eq_ignore_ascii_case(name))
}

/// The condition of the rows past the values of the keys: after them in the order of the
/// query, or before them when it reads backwards.
fn past(keys: &[Key], values: &[Value], backwards: bool) -> Cond {
    let up = |key: &Key| key.descending == backwards;
    let op = |key: &Key| if up(key) { Op::Gt } else { Op::Lt };
    let value = |index: usize| Expr::Value(values[index].clone());

    // Keys in the same direction compare as a row, which an index of them reads.
    if keys.iter().all(|key| up(key) == up(&keys[0])) {
        if let [key] = keys {
            return Cond::Compare {
                left: key.expr.clone(),
                op: op(key),
                right: value(0),
            };
        }

        return Cond::Rows {
            left: keys.iter().map(|key| key.expr.clone()).collect(),
            op: op(&keys[0]),
            right: (0..keys.len()).map(value).collect(),
        };
    }

    // `a >= ? AND (a > ? OR (a = ? AND ..))`: the first bound lets an index of `a` help.
    fn expanded(keys: &[Key], values: &[Expr], up: &dyn Fn(&Key) -> bool) -> Cond {
        let key = &keys[0];
        let compare = |op: Op| Cond::Compare {
            left: key.expr.clone(),
            op,
            right: values[0].clone(),
        };
        let strict = compare(if up(key) { Op::Gt } else { Op::Lt });

        if keys.len() == 1 {
            return strict;
        }

        Cond::Any(vec![
            strict,
            Cond::All(vec![
                compare(Op::Eq),
                expanded(&keys[1..], &values[1..], up),
            ]),
        ])
    }

    let values: Vec<Expr> = (0..keys.len()).map(value).collect();
    let first = &keys[0];

    Cond::All(vec![
        Cond::Compare {
            left: first.expr.clone(),
            op: if up(first) { Op::Ge } else { Op::Le },
            right: values[0].clone(),
        },
        expanded(keys, &values, &up),
    ])
}

/// Where a page starts: the values of the keys of a row, and whether the page is after it.
struct Cursor {
    values: Vec<Json>,
    next: bool,
}

impl Cursor {
    /// `{"created_at":..,"id":..,"_pointsToNextItems":true}` in URL-safe base64, as the
    /// cursors of Laravel.
    fn encode(keys: &[Key], values: &[Json], next: bool) -> String {
        let mut object: Map<String, Json> = keys
            .iter()
            .zip(values)
            .map(|(key, value)| (key.name.clone(), value.clone()))
            .collect();

        object.insert(POINTS_TO_NEXT.into(), Json::Bool(next));
        CURSOR.encode(Json::Object(object).to_string())
    }

    /// The cursor of a text, when it is one of these keys. Only their values are read, so a
    /// name that a client wrote never reaches the SQL.
    fn decode(text: &str, keys: &[Key]) -> Option<Self> {
        let bytes = CURSOR.decode(text.trim()).ok()?;
        let Json::Object(object) = serde_json::from_slice(&bytes).ok()? else {
            return None;
        };
        let Some(Json::Bool(next)) = object.get(POINTS_TO_NEXT) else {
            return None;
        };
        let values = keys
            .iter()
            .map(|key| match object.get(&key.name)? {
                value @ (Json::Bool(_) | Json::Number(_) | Json::String(_)) => Some(value.clone()),
                _ => None,
            })
            .collect::<Option<_>>()?;

        Some(Self {
            values,
            next: *next,
        })
    }
}

/// The name of the private column of a key, taken out of the rows.
fn private(index: usize) -> String {
    format!("athenna_cursor_{index}")
}

/// The rows of a page: at least 1, at most `database.max_limit` unless trusted, and one less
/// than what PostgreSQL reads, for the row that says whether another page comes.
fn page_size(limit: u64, trusted: bool) -> u64 {
    let limit = limit.max(1);
    let limit = if trusted {
        limit
    } else {
        limit.min(Config::get::<DatabaseConfig>().max_limit.max(1))
    };

    limit.min(MAX_ROWS - 1)
}

/// The rows of the page, without the one more that says whether another page comes.
fn trim<R>(mut rows: Vec<R>, limit: u64) -> (Vec<R>, bool) {
    let more = rows.len() as u64 > limit;

    rows.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    (rows, more)
}

/// Run both: at the same time on the pool, each one on its connection, or one after the
/// other in a transaction. Both end before an error returns, so no query stops halfway.
async fn both<A, B>(
    first: impl Future<Output = Result<A, DatabaseError>>,
    second: impl Future<Output = Result<B, DatabaseError>>,
    together: bool,
) -> Result<(A, B), DatabaseError> {
    if together {
        let (first, second) = tokio::join!(first, second);

        return Ok((first?, second?));
    }

    let first = first.await?;

    Ok((first, second.await?))
}

fn invalid(reason: &str) -> DatabaseError {
    DatabaseError::InvalidSql {
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::Database;
    use crate::query::compile::condition_text;
    use serde_json::json;

    fn key(name: &str, descending: bool) -> Key {
        Key {
            name: name.into(),
            expr: Expr::Column(name.into()),
            descending,
        }
    }

    fn values(count: usize) -> Vec<Value> {
        (0..count).map(|index| Value::Int(index as i64)).collect()
    }

    #[test]
    fn one_key_compares_with_its_direction() {
        let text = |descending, backwards| {
            condition_text(&past(&[key("id", descending)], &values(1), backwards))
        };

        assert_eq!(text(false, false), r#""id" > ?"#);
        assert_eq!(text(true, false), r#""id" < ?"#);
        assert_eq!(text(false, true), r#""id" < ?"#);
        assert_eq!(text(true, true), r#""id" > ?"#);
    }

    #[test]
    fn keys_in_one_direction_compare_as_a_row() {
        let keys = [key("created_at", true), key("id", true)];

        assert_eq!(
            condition_text(&past(&keys, &values(2), false)),
            r#"("created_at", "id") < (?, ?)"#
        );
        assert_eq!(
            condition_text(&past(&keys, &values(2), true)),
            r#"("created_at", "id") > (?, ?)"#
        );
    }

    #[test]
    fn keys_in_mixed_directions_expand_with_a_bound_on_the_first() {
        let keys = [key("score", true), key("name", false), key("id", false)];

        assert_eq!(
            condition_text(&past(&keys, &values(3), false)),
            r#""score" <= ? AND ("score" < ? OR ("score" = ? AND ("name" > ? OR ("name" = ? AND "id" > ?))))"#
        );
        assert_eq!(
            condition_text(&past(&keys[..2], &values(2), true)),
            r#""score" >= ? AND ("score" > ? OR ("score" = ? AND "name" < ?))"#
        );
    }

    #[test]
    fn a_cursor_reads_back_only_the_keys_of_the_order() {
        let keys = [key("created_at", false), key("id", false)];
        let values = [json!("2026-11-04T02:41:00.000001Z"), json!(42)];
        let text = Cursor::encode(&keys, &values, false);
        let cursor = Cursor::decode(&text, &keys).unwrap();

        assert!(!text.contains('='), "{text}");
        assert_eq!(cursor.values, values);
        assert!(!cursor.next);
        let padded = format!("{text}{}", "=".repeat((4 - text.len() % 4) % 4));

        assert!(Cursor::decode(&padded, &keys).is_some());
        // Another order, as `id` only, reads the keys that it has.
        assert_eq!(
            Cursor::decode(&text, &keys[1..]).unwrap().values,
            [json!(42)]
        );
        assert!(Cursor::decode(&text, &[key("title", false)]).is_none());
        assert!(Cursor::decode("%%%", &keys).is_none());
    }

    #[test]
    fn an_alias_compares_what_it_selects() {
        let query = Database::table("users")
            .select([
                crate::col("users.email").alias("contact"),
                crate::col("points").sum().alias("total"),
            ])
            .select(["name as nick", "users.id"])
            .query;
        let text = |name: &str| match compared(&query, name, "cursor_paginate").unwrap() {
            Expr::Column(column) => column,
            Expr::Aggregate { column, .. } => format!("sum of {column}"),
            _ => "other".into(),
        };

        assert_eq!(text("contact"), "users.email");
        assert_eq!(text("total"), "sum of points");
        assert_eq!(text("nick"), "name");
        assert_eq!(text("id"), "users.id");
        assert_eq!(text("users.contact"), "users.contact");
        assert_eq!(text("created_at"), "created_at");
    }

    #[test]
    fn the_size_of_a_page_stays_inside_what_postgresql_reads() {
        assert_eq!(page_size(0, true), 1);
        assert_eq!(page_size(u64::MAX, true), MAX_ROWS - 1);
        assert_eq!(trim(vec![1, 2, 3], 2), (vec![1, 2], true));
        assert_eq!(trim(vec![1, 2], 2), (vec![1, 2], false));
    }
}
