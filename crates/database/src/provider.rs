use athenna_common::Result;
use athenna_config::Config;
use athenna_ioc::prelude::*;

use crate::{Database, DatabaseConfig, DatabaseError};

/// Checks the connections of the configuration when the application starts, and closes
/// them when it stops. A connection opens on its first query.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::DatabaseProvider;
/// use athenna_ioc::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// athenna_config::Config::set("database.default", "nothing").unwrap();
///
/// assert!(DatabaseProvider.register().await.is_err());
/// # }
/// ```
#[provider]
#[derive(Debug, Clone, Copy)]
pub struct DatabaseProvider;

impl Provider for DatabaseProvider {
    async fn register(&self) -> Result<()> {
        check()?;
        Ok(())
    }

    async fn shutdown(&self) -> Result<()> {
        Database::close_all().await?;
        Ok(())
    }
}

/// Every connection of the configuration has a driver, and the default one exists.
fn check() -> std::result::Result<(), DatabaseError> {
    let database = Config::get::<DatabaseConfig>();

    if !database.connections.contains_key(&database.default) {
        return Err(DatabaseError::NotConfigured {
            connection: database.default.clone(),
        });
    }

    for name in database.connections.keys() {
        Database::connection(name)?;
    }

    Ok(())
}
