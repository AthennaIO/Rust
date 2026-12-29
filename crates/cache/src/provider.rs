use athenna_common::Result;
use athenna_config::Config;
use athenna_ioc::prelude::*;

use crate::{Cache, CacheConfig, CacheError, StoreFactory};

/// Checks the stores when the application starts, so a store that cannot work stops it
/// there and not in the middle of a request: a `cache.default` that is not a store, a
/// driver that does not exist, or a URL of Redis that is not valid. It never reaches Redis.
/// The shutdown of the application closes the connections of the stores.
///
/// The boot of the application runs it. A project never uses it.
///
/// # Examples
///
/// ```no_run
/// use athenna_cache::CacheProvider;
/// use athenna_ioc::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// athenna_config::Config::set("cache.default", "nothing").unwrap();
///
/// assert!(CacheProvider.register().await.is_err());
/// # }
/// ```
#[provider]
#[derive(Debug, Clone, Copy)]
pub struct CacheProvider;

impl Provider for CacheProvider {
    async fn register(&self) -> Result<()> {
        check()?;
        Ok(())
    }

    async fn shutdown(&self) -> Result<()> {
        Cache::close_all().await?;
        Ok(())
    }
}

/// Build the driver of each store, and check the default one.
fn check() -> std::result::Result<(), CacheError> {
    let cache = Config::get::<CacheConfig>();

    if !cache.stores.contains_key(&cache.default) {
        return Err(CacheError::NotConfigured {
            store: cache.default.clone(),
        });
    }

    for name in cache.stores.keys() {
        StoreFactory::fabricate(name)?;
    }

    Ok(())
}
