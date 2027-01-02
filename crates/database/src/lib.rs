//! Models, queries, migrations and transactions.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). [`Database`] runs
//! the queries of the connections of the configuration `database`: `postgres`, with the
//! feature `postgres`, or a driver of the project.
//!
//! ```no_run
//! use athenna_database::prelude::*;
//!
//! # async fn example() -> Result<(), DatabaseError> {
//! let users = Database::raw("SELECT * FROM users WHERE email = ?")
//!     .bind("ana@example.com")
//!     .fetch_all()
//!     .await?;
//! # Ok(())
//! # }
//! ```

extern crate self as athenna_database;

mod config;
mod database;
mod driver;
mod drivers;
mod error;
mod listen;
mod lock;
pub mod model;
mod provider;
mod query;
mod raw;
mod record;
// Read by every driver of SQL; with none turned on, nothing reads it.
#[cfg_attr(not(feature = "postgres"), allow(dead_code))]
mod sql;
mod sticky;
mod testing;
mod transaction;
mod value;

pub use athenna_database_macros::model;
pub use config::{ConnectionConfig, DatabaseConfig, SslMode};
pub use database::{Connection, Database};
pub use driver::{Capabilities, Driver, DriverFactory, Helper, NoTransactions, Session, Statement};
#[cfg(feature = "postgres")]
pub use drivers::{PostgresDriver, PostgresSession};
pub use error::DatabaseError;
pub use listen::QueryExecuted;
pub use lock::InLock;
pub use provider::DatabaseProvider;
pub use query::{
    Column, Condition, Create, CreateMany, CursorPaginate, FullText, Operand, Ordered, Paginate,
    QueryBuilder, RawExpr, Relevance, Selected, Update, col, exists, full_text, raw,
};
pub use raw::{Raw, RawSql};
pub use record::Record;
pub use transaction::{InTransaction, Isolation, Transaction, TransactionOptions};
pub use value::Value;

/// What the macros of Athenna call. Not for applications.
#[doc(hidden)]
pub mod __private {
    pub use serde;

    /// The value of the column, taken out of the row, for the model that `#[model]` reads.
    ///
    /// # Errors
    ///
    /// [`crate::DatabaseError::Decode`] when the column is not there or does not convert.
    #[doc(hidden)]
    pub fn column<T: serde::de::DeserializeOwned>(
        record: &mut crate::Record,
        column: &str,
    ) -> Result<T, crate::DatabaseError> {
        record.take(column)
    }

    /// Copy the database of each connection for the test of this process:
    /// `#[athenna::test(database = copy)]` calls it before the setup.
    ///
    /// # Errors
    ///
    /// The error of the database, as one that another connection is using, which a copy
    /// cannot read.
    #[doc(hidden)]
    pub async fn copy_databases() -> Result<(), crate::DatabaseError> {
        crate::testing::copy_databases().await
    }

    /// The name that `Database::lock()` takes for the key in the transaction of the test of
    /// this process, for a test that looks for it in `pg_locks`.
    #[doc(hidden)]
    pub fn test_lock_name(key: &str) -> String {
        crate::testing::lock_name(key)
    }

    /// Run a request, or a command, whose reads stay on the primary after it writes: the
    /// server of `athenna-http` and the console of `athenna-core` call it.
    #[doc(hidden)]
    pub fn sticky<F: std::future::Future>(
        future: F,
    ) -> impl std::future::Future<Output = F::Output> {
        crate::sticky::scope(future)
    }
}

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{
        ConnectionConfig, Database, DatabaseConfig, DatabaseError, Isolation, QueryBuilder, RawSql,
        Record, SslMode, Transaction, col, exists, full_text, model, raw,
    };
}

// The packages that this one will use. Cargo already checks their order, and each line
// goes away when its package is used for real.
use athenna_artisan as _;
use athenna_logger as _;
