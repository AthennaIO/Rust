use std::collections::BTreeMap;
use std::time::Duration;

use athenna_common::Secret;
use athenna_config::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The configuration of cache, in the section `cache`.
///
/// Return it from a `#[config]` function to create your own stores. `CACHE_STORE` chooses
/// the default store, `memory` when it is not set.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_cache::prelude::*;
/// use athenna_config::prelude::*;
///
/// #[config]
/// fn cache() -> CacheConfig {
///     CacheConfig {
///         stores: CacheConfig::stores([
///             ("memory", StoreConfig::memory()),
///             ("sessions", StoreConfig::memory().max_items(10_000)),
///         ]),
///         ..CacheConfig::default()
///     }
/// }
///
/// let cache = Config::get::<CacheConfig>();
///
/// assert_eq!(cache.default, "memory");
/// assert_eq!(cache.stores["sessions"].max_items, Some(10_000));
/// ```
#[section("cache")]
#[derive(Debug, Clone)]
pub struct CacheConfig {
    /// The store of `Cache::get()` and the other functions of `Cache`, from `CACHE_STORE`.
    #[env("CACHE_STORE", default = "memory")]
    pub default: String,

    /// The stores, by name.
    #[default(default_stores())]
    pub stores: BTreeMap<String, StoreConfig>,
}

impl Default for CacheConfig {
    /// The configuration of the environment, as when there is no `#[config]` function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::CacheConfig;
    ///
    /// assert!(CacheConfig::default().stores.contains_key("memory"));
    /// ```
    fn default() -> Self {
        Self::from_env()
    }
}

impl CacheConfig {
    /// The stores of a list of names and stores.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{CacheConfig, StoreConfig};
    ///
    /// let stores = CacheConfig::stores([("memory", StoreConfig::memory())]);
    ///
    /// assert_eq!(stores["memory"].driver, "memory");
    /// ```
    pub fn stores<N: Into<String>>(
        stores: impl IntoIterator<Item = (N, StoreConfig)>,
    ) -> BTreeMap<String, StoreConfig> {
        stores
            .into_iter()
            .map(|(name, store)| (name.into(), store))
            .collect()
    }
}

/// The stores without a configuration: `memory`, and `redis` of `REDIS_URL` with the
/// feature `redis`.
fn default_stores() -> BTreeMap<String, StoreConfig> {
    #[allow(unused_mut)]
    let mut stores = CacheConfig::stores([("memory", StoreConfig::memory())]);

    #[cfg(feature = "redis")]
    stores.insert(
        "redis".into(),
        StoreConfig::redis(env("REDIS_URL", "redis://127.0.0.1:6379")),
    );

    stores
}

/// Where the values of a store are: the options of one store of `cache.stores`.
///
/// Start it with its driver, as `StoreConfig::redis(url)`, and add the options. The texts
/// are `String`s, so `env("REDIS_URL", "")` reads them from the `.env` file, and a text
/// written in the code needs `.into()`. An empty text leaves the option out.
///
/// # Examples
///
/// ```
/// use athenna_cache::StoreConfig;
/// use std::time::Duration;
///
/// let store = StoreConfig::redis("redis://localhost:6379/1".into())
///     .prefix("orders".into())
///     .ttl(Duration::from_secs(60));
///
/// assert_eq!(store.prefix.as_deref(), Some("orders"));
/// assert!(!format!("{store:?}").contains("localhost"));
/// ```
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StoreConfig {
    /// The driver, as `memory` or `redis`.
    pub driver: String,
    /// How long a value lives when `set()` has no `.ttl()`. Without it, a value never
    /// expires.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl: Option<Duration>,
    /// For `redis`: the keys become `prefix:key`, so two applications can share a
    /// database.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// `false` turns the store off: every read misses and every write is dropped, as in
    /// the tests of something that must not depend on the cache. `add()` and locks return
    /// `true` for everyone on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// For `memory`: how many values it keeps, 1000 when it has none. When it is full, the
    /// value used the longest time ago leaves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_items: Option<u64>,
    /// For `memory`: the most bytes of one value. A bigger value is not kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_entry_size: Option<u64>,
    /// For `redis`: the URL, as `redis://user:password@host:6379/0`, or `rediss://` for
    /// TLS. Without it, the URL of `host`, `port` and the other options.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<Secret<String>>,
    /// For `redis`: the host, when it has no `url`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// For `redis`: the port, 6379 when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// For `redis`: the user, when it has no `url`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// For `redis`: the password, when it has no `url`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<Secret<String>>,
    /// For `redis`: the number of the database. It wins over the one of the URL, which is
    /// 0 when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub database: Option<u32>,
    /// For `redis`: `redis`, or `rediss` for TLS, when it has no `url`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    /// The options of a driver of the project, read with [`StoreConfig::read_option()`].
    #[serde(flatten)]
    pub options: BTreeMap<String, Value>,
}

impl StoreConfig {
    /// A store of a driver, such as one that the project created with
    /// `StoreFactory::create_driver()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// let store = StoreConfig::new("memcached").option("server", "127.0.0.1:11211");
    ///
    /// assert_eq!(store.driver, "memcached");
    /// ```
    pub fn new(driver: impl Into<String>) -> Self {
        Self {
            driver: driver.into(),
            ..Self::default()
        }
    }

    /// A store in the memory of the program, with 1000 values at most. Each store has its
    /// own values, kept while the program runs.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// assert_eq!(StoreConfig::memory().driver, "memory");
    /// ```
    pub fn memory() -> Self {
        Self::new("memory")
    }

    /// A store in Redis, or Valkey, by its URL. It needs the feature `redis`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// let store = StoreConfig::redis("redis://localhost:6379".into());
    ///
    /// assert_eq!(store.driver, "redis");
    /// assert!(StoreConfig::redis(String::new()).url.is_none());
    /// ```
    pub fn redis(url: String) -> Self {
        Self {
            url: filled(url).map(Secret::new),
            ..Self::new("redis")
        }
    }

    /// How long a value lives when `set()` has no `.ttl()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    /// use std::time::Duration;
    ///
    /// let store = StoreConfig::memory().ttl(Duration::from_secs(60));
    ///
    /// assert_eq!(store.ttl, Some(Duration::from_secs(60)));
    /// ```
    pub fn ttl(mut self, ttl: Duration) -> Self {
        self.ttl = Some(ttl);
        self
    }

    /// The prefix of the keys of `redis`, which become `prefix:key`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// let store = StoreConfig::redis("redis://localhost:6379".into()).prefix("orders".into());
    ///
    /// assert_eq!(store.prefix.as_deref(), Some("orders"));
    /// ```
    pub fn prefix(mut self, prefix: String) -> Self {
        self.prefix = filled(prefix);
        self
    }

    /// Turn the store on or off. Off, every read misses and every write is dropped.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// assert_eq!(StoreConfig::memory().enabled(false).enabled, Some(false));
    /// ```
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = Some(enabled);
        self
    }

    /// How many values `memory` keeps. When it is full, the value used the longest time ago
    /// leaves.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// assert_eq!(StoreConfig::memory().max_items(10).max_items, Some(10));
    /// ```
    pub fn max_items(mut self, max_items: u64) -> Self {
        self.max_items = Some(max_items);
        self
    }

    /// The most bytes of one value of `memory`. A bigger value is not kept.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// assert_eq!(StoreConfig::memory().max_entry_size(1024).max_entry_size, Some(1024));
    /// ```
    pub fn max_entry_size(mut self, bytes: u64) -> Self {
        self.max_entry_size = Some(bytes);
        self
    }

    /// The host of `redis`, when it has no URL.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// let store = StoreConfig::new("redis").host("localhost".into()).port(6380);
    ///
    /// assert_eq!(store.host.as_deref(), Some("localhost"));
    /// ```
    pub fn host(mut self, host: String) -> Self {
        self.host = filled(host);
        self
    }

    /// The port of `redis`, when it has no URL.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// assert_eq!(StoreConfig::new("redis").port(6380).port, Some(6380));
    /// ```
    pub fn port(mut self, port: u16) -> Self {
        self.port = Some(port);
        self
    }

    /// The user and the password of `redis`, when it has no URL. An empty user is no user.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// let store = StoreConfig::new("redis").credentials("app".into(), "s3cr3t".into());
    ///
    /// assert!(!format!("{store:?}").contains("s3cr3t"));
    /// ```
    pub fn credentials(mut self, username: String, password: String) -> Self {
        self.username = filled(username);
        self.password = filled(password).map(Secret::new);
        self
    }

    /// The number of the database of `redis`. It wins over the one of the URL.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// assert_eq!(StoreConfig::redis("redis://localhost".into()).database(2).database, Some(2));
    /// ```
    pub fn database(mut self, database: u32) -> Self {
        self.database = Some(database);
        self
    }

    /// The protocol of `redis` when it has no URL: `rediss` for TLS.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// let store = StoreConfig::new("redis").host("cache.example.com".into()).protocol("rediss".into());
    ///
    /// assert_eq!(store.protocol.as_deref(), Some("rediss"));
    /// ```
    pub fn protocol(mut self, protocol: String) -> Self {
        self.protocol = filled(protocol);
        self
    }

    /// An option of a driver of the project, read with [`StoreConfig::read_option()`]. Its
    /// name must not be the one of a field, as `port`: the field would receive it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// let store = StoreConfig::new("memcached").option("server", "127.0.0.1:11211");
    ///
    /// assert_eq!(store.read_option::<String>("server").as_deref(), Some("127.0.0.1:11211"));
    /// ```
    pub fn option(mut self, name: impl Into<String>, value: impl Serialize) -> Self {
        if let Ok(value) = serde_json::to_value(value) {
            self.options.insert(name.into(), value);
        }
        self
    }

    /// An option of a driver of the project, as its type. `None` when it is missing or of
    /// another type.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreConfig;
    ///
    /// let store = StoreConfig::new("memcached").option("pool_size", 8);
    ///
    /// assert_eq!(store.read_option::<u16>("pool_size"), Some(8));
    /// assert_eq!(store.read_option::<u16>("timeout"), None);
    /// ```
    pub fn read_option<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        self.options
            .get(name)
            .and_then(|value| T::deserialize(value).ok())
    }

    /// If the store is on.
    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled != Some(false)
    }
}

/// The text, when it is not empty: an empty option, as a variable missing from `.env`, is
/// no option.
fn filled(text: String) -> Option<String> {
    match text.is_empty() {
        true => None,
        false => Some(text),
    }
}
