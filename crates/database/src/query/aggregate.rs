//! The aggregates of a query: `count`, `sum`, `avg`, `min` and `max`.

use serde::de::DeserializeOwned;

use super::QueryBuilder;
use super::compile;
use super::condition::{Aggregate, Function};
use crate::DatabaseError;
use crate::record::reason;

impl QueryBuilder {
    /// How many rows [`QueryBuilder::find_many()`] would read: with `group_by()` or
    /// `having()`, how many groups; with `limit()` or `offset()`, at most the limit.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let users: u64 = Database::table("users").filter(col("active").eq(true)).count().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn count(self) -> Result<u64, DatabaseError> {
        self.count_of("count", "*", false).await
    }

    /// How many rows have a value in the column, that is not `NULL`.
    ///
    /// # Errors
    ///
    /// The error of the database, or [`DatabaseError::InvalidSql`] with `group_by()`, whose
    /// groups would mix: select `col(..).count()` and read the rows instead.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let with_phone: u64 = Database::table("users").count_column("phone").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn count_column(self, column: impl Into<String>) -> Result<u64, DatabaseError> {
        self.count_of("count_column", &column.into(), false).await
    }

    /// How many different values the column has, without `NULL`.
    ///
    /// # Errors
    ///
    /// The error of the database, or [`DatabaseError::InvalidSql`] with `group_by()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let buyers: u64 = Database::table("orders").count_distinct("user_id").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn count_distinct(self, column: impl Into<String>) -> Result<u64, DatabaseError> {
        self.count_of("count_distinct", &column.into(), true).await
    }

    /// The average of the column, or `None` when no row has a value.
    ///
    /// # Errors
    ///
    /// The error of the database, or [`DatabaseError::InvalidSql`] with `group_by()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let rating: Option<f64> = Database::table("reviews").avg("stars").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn avg(self, column: impl Into<String>) -> Result<Option<f64>, DatabaseError> {
        self.value_of("avg", Function::Avg, &column.into(), false)
            .await
    }

    /// The average of the different values of the column, or `None` when no row has a
    /// value.
    ///
    /// # Errors
    ///
    /// The error of the database, or [`DatabaseError::InvalidSql`] with `group_by()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let price: Option<f64> = Database::table("products").avg_distinct("price").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn avg_distinct(
        self,
        column: impl Into<String>,
    ) -> Result<Option<f64>, DatabaseError> {
        self.value_of("avg_distinct", Function::Avg, &column.into(), true)
            .await
    }

    /// The sum of the column, or `None` when no row has a value. PostgreSQL sums a `bigint`
    /// as `numeric`, which an `i64` reads, and a `String` with every digit.
    ///
    /// # Errors
    ///
    /// The error of the database, a sum that does not decode into `T`, as `12.5` into an
    /// `i64`, or [`DatabaseError::InvalidSql`] with `group_by()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let sold: Option<i64> = Database::table("orders").filter(col("status").eq("paid")).sum("quantity").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn sum<T: DeserializeOwned>(
        self,
        column: impl Into<String>,
    ) -> Result<Option<T>, DatabaseError> {
        self.value_of("sum", Function::Sum, &column.into(), false)
            .await
    }

    /// The sum of the different values of the column, or `None` when no row has a value.
    ///
    /// # Errors
    ///
    /// The error of the database, a sum that does not decode into `T`, or
    /// [`DatabaseError::InvalidSql`] with `group_by()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let prices: Option<i64> = Database::table("products").sum_distinct("price").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn sum_distinct<T: DeserializeOwned>(
        self,
        column: impl Into<String>,
    ) -> Result<Option<T>, DatabaseError> {
        self.value_of("sum_distinct", Function::Sum, &column.into(), true)
            .await
    }

    /// The lowest value of the column, or `None` when no row has a value. A JSON path
    /// compares its text, as in [`max()`](Self::max).
    ///
    /// # Errors
    ///
    /// The error of the database, a value that does not decode into `T`, or
    /// [`DatabaseError::InvalidSql`] with `group_by()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let youngest: Option<i32> = Database::table("users").min("age").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn min<T: DeserializeOwned>(
        self,
        column: impl Into<String>,
    ) -> Result<Option<T>, DatabaseError> {
        self.value_of("min", Function::Min, &column.into(), false)
            .await
    }

    /// The highest value of the column, or `None` when no row has a value. A JSON path
    /// compares its text, so `"9"` is above `"10"`: cast it in `select_raw()` to compare
    /// numbers.
    ///
    /// # Errors
    ///
    /// The error of the database, a value that does not decode into `T`, or
    /// [`DatabaseError::InvalidSql`] with `group_by()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let highest: Option<i64> = Database::table("users").max("votes").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn max<T: DeserializeOwned>(
        self,
        column: impl Into<String>,
    ) -> Result<Option<T>, DatabaseError> {
        self.value_of("max", Function::Max, &column.into(), false)
            .await
    }

    async fn count_of(
        self,
        method: &str,
        column: &str,
        distinct: bool,
    ) -> Result<u64, DatabaseError> {
        let aggregate = Aggregate {
            function: Function::Count,
            distinct,
        };

        // `having()` without `group_by()` may leave no row: nothing counted.
        Ok(self
            .aggregate(method, aggregate, column)
            .await?
            .map(decode)
            .transpose()?
            .unwrap_or_default())
    }

    async fn value_of<T: DeserializeOwned>(
        self,
        method: &str,
        function: Function,
        column: &str,
        distinct: bool,
    ) -> Result<Option<T>, DatabaseError> {
        let aggregate = Aggregate { function, distinct };

        self.aggregate(method, aggregate, column)
            .await?
            .map(decode)
            .transpose()
    }

    /// The value of the aggregate, or `None` without a row or for `NULL`.
    async fn aggregate(
        self,
        method: &str,
        aggregate: Aggregate,
        column: &str,
    ) -> Result<Option<serde_json::Value>, DatabaseError> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }

        let sql = compile::aggregate(&self.query, method, aggregate, column)?;
        let rows = self.fetch_sql(sql).await?;

        Ok(rows
            .first()
            .and_then(|row| row.value("aggregate"))
            .filter(|value| !value.is_null())
            .cloned())
    }
}

/// A decimal without a fraction as a whole number, as `40.00` of a `numeric(10, 2)` as `40`,
/// so an integer reads it.
fn whole(text: &str) -> &str {
    match text.split_once('.') {
        Some((whole, fraction)) if fraction.bytes().all(|digit| digit == b'0') => whole,
        _ => text,
    }
}

/// The aggregate as `T`. PostgreSQL gives a `numeric` as text, to keep every digit, so a
/// text that is a number reads as the number too; a number that does not fit `T`, as
/// `12.5` for an `i64`, is an error, never cut.
fn decode<T: DeserializeOwned>(value: serde_json::Value) -> Result<T, DatabaseError> {
    let error = match T::deserialize(&value) {
        Ok(decoded) => return Ok(decoded),
        Err(error) => error,
    };

    if let serde_json::Value::String(text) = &value
        && let Ok(number) = whole(text).parse::<serde_json::Number>()
        && let Ok(decoded) = T::deserialize(&serde_json::Value::Number(number))
    {
        return Ok(decoded);
    }

    Err(DatabaseError::Decode {
        reason: format!(r#"the column "aggregate": {}"#, reason(&error)),
    })
}
