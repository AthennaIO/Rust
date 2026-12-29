//! One API for memory and Redis caches.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). [`Cache`] keeps
//! values in the stores of the configuration `cache`: `memory`, in the memory of the
//! program, and `redis` with the feature `redis`. Any value that `serde` writes is kept,
//! and read back as the type asked.
//!
//! ```
//! use athenna_cache::prelude::*;
//! use athenna_common::prelude::*;
//!
//! # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
//! Cache::set("users:1:name", "Ana").ttl(10.minutes()).await?;
//!
//! let name = Cache::get::<String>("users:1:name").await?;
//! # Ok::<(), athenna_common::Exception>(())
//! # })?;
//! # Ok::<(), athenna_common::Exception>(())
//! ```

mod cache;
mod config;
mod driver;
mod drivers;
mod error;
mod lock;
mod provider;
mod store;
mod value;

pub use cache::Cache;
pub use config::{CacheConfig, StoreConfig};
pub use driver::{Driver, StoreFactory};
pub use drivers::MemoryDriver;
#[cfg(feature = "redis")]
pub use drivers::RedisDriver;
pub use error::CacheError;
pub use lock::Lock;
pub use provider::CacheProvider;
pub use store::{Add, Remember, Set, Store};

/// The crate `redis` of [`RedisDriver::client()`], so a script of Lua uses the same version
/// as the store. It needs the feature `redis`.
///
/// # Examples
///
/// ```no_run
/// use athenna_cache::redis::Script;
///
/// let script = Script::new("return redis.call('GET', KEYS[1])");
/// ```
#[cfg(feature = "redis")]
pub use redis;

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{Cache, CacheConfig, CacheError, Lock, Store, StoreConfig};
}
