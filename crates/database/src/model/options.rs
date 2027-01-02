//! How the query of a model runs: its locks, its connection, its transaction and its time.

use std::time::Duration;

use super::{Model, ModelQueryBuilder};
use crate::{DatabaseError, QueryBuilder, Statement, Transaction};

impl<M: Model> ModelQueryBuilder<M> {
    /// Lock the rows it reads until the end of the transaction, as
    /// [`QueryBuilder::for_update()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Product { pub id: i64, pub stock: i32 }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// Database::transaction(async || {
    ///     let product = Product::query().filter(Product::id.eq(7)).for_update().find_or_fail().await?;
    ///
    ///     Ok::<(), DatabaseError>(())
    /// })
    /// .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn for_update(self) -> Self {
        self.map(QueryBuilder::for_update)
    }

    /// Lock the rows as [`ModelQueryBuilder::for_update()`], but let a row of another table
    /// point to them meanwhile.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Customer { pub id: i64 }
    /// let query = Customer::query().filter(Customer::id.eq(7)).for_no_key_update();
    /// ```
    pub fn for_no_key_update(self) -> Self {
        self.map(QueryBuilder::for_no_key_update)
    }

    /// Lock the rows against writes until the transaction ends; others may still read them.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Plan { pub id: i64 }
    /// let query = Plan::query().filter(Plan::id.eq(3)).for_share();
    /// ```
    pub fn for_share(self) -> Self {
        self.map(QueryBuilder::for_share)
    }

    /// Skip the rows that another transaction locked, as a queue of jobs.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Job { pub id: i64 }
    /// let next = Job::query().order_by(Job::id).limit(1).for_update().skip_locked();
    /// ```
    pub fn skip_locked(self) -> Self {
        self.map(QueryBuilder::skip_locked)
    }

    /// Fail at once, instead of waiting, when another transaction locked a row.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Seat { pub id: i64 }
    /// let seat = Seat::query().filter(Seat::id.eq(12)).for_update().no_wait();
    /// ```
    pub fn no_wait(self) -> Self {
        self.map(QueryBuilder::no_wait)
    }

    /// Lock only the rows of these tables of a join, by their names or aliases.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Order { pub id: i64, pub customer_id: i64 }
    /// let query = Order::query()
    ///     .join("customers", col("customers.id").eq(Order::customer_id))
    ///     .for_update()
    ///     .lock_only(["orders"]);
    /// ```
    pub fn lock_only<I>(self, tables: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        self.map(|query| query.lock_only(tables))
    }

    /// Read from the primary, even when the connection has replicas.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Order { pub id: i64 }
    /// let query = Order::query().filter(Order::id.eq(7)).use_write_connection();
    /// ```
    pub fn use_write_connection(self) -> Self {
        self.map(QueryBuilder::use_write_connection)
    }

    /// The most time that PostgreSQL may take to run the query: past it,
    /// [`DatabaseError::QueryTimeout`]. See [`QueryBuilder::timeout()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Order { pub id: i64 }
    /// use std::time::Duration;
    ///
    /// let query = Order::query().timeout(Duration::from_secs(5));
    /// ```
    pub fn timeout(self, timeout: Duration) -> Self {
        self.map(|query| query.timeout(timeout))
    }

    /// Run in a transaction of [`Database::start_transaction()`](crate::Database), which
    /// must be of the connection of the model. Inside `Database::transaction()` a query joins
    /// the transaction by itself.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Product { pub id: i64, pub stock: i32 }
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    /// let product = Product::query().filter(Product::id.eq(7)).transaction(&trx).for_update().find().await?;
    ///
    /// trx.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn transaction(self, transaction: &Transaction) -> Self {
        self.map(|query| query.in_transaction(transaction))
    }

    /// The SQL that the query of `find_many()` sends, with `$1`, `$2` for the values, without
    /// running it.
    ///
    /// # Errors
    ///
    /// What is wrong with the query, as a name that is not a name.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub age: i32 }
    /// let statement = User::query().filter(User::age.ge(18)).to_sql()?;
    ///
    /// assert_eq!(
    ///     statement.sql(),
    ///     r#"SELECT "users"."id", "users"."age" FROM "users" WHERE "users"."age" >= $1"#,
    /// );
    /// # Ok::<(), DatabaseError>(())
    /// ```
    pub fn to_sql(&self) -> Result<Statement, DatabaseError> {
        self.clone().rows().to_sql()
    }
}
