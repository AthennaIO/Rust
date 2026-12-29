use std::any::Any;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, PoisonError, RwLock};
use std::time::Duration;

use athenna_common::__private::with_exposed_secrets;
use athenna_config::Config;

use crate::drivers::MemoryDriver;
use crate::{CacheConfig, CacheError, Store, StoreConfig};

/// Where a store keeps its values. `memory` and `redis` implement it, and so does a
/// driver of the project, created with [`StoreFactory::create_driver()`].
///
/// A driver keeps texts: the store turns the values into texts, applies the TTL of its
/// configuration and turns the store off when it is disabled. `has()` and `pull()` have a
/// default from `get()` and `delete()`. A driver that releases locks implements
/// `release_lock()`, which must delete the lock only when its owner holds it.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_cache::prelude::*;
/// use athenna_cache::{Driver, StoreFactory};
/// use athenna_config::Config;
/// use std::collections::HashMap;
/// use std::sync::Mutex;
/// use std::time::Duration;
///
/// /// Keeps the values in a map, without TTL.
/// #[derive(Default)]
/// struct MapDriver {
///     values: Mutex<HashMap<String, String>>,
/// }
///
/// impl MapDriver {
///     fn values(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
///         self.values.lock().unwrap_or_else(|error| error.into_inner())
///     }
/// }
///
/// impl Driver for MapDriver {
///     async fn get(&self, key: &str) -> Result<Option<String>, CacheError> {
///         Ok(self.values().get(key).cloned())
///     }
///
///     async fn set(&self, key: &str, value: String, _: Option<Duration>) -> Result<(), CacheError> {
///         self.values().insert(key.into(), value);
///         Ok(())
///     }
///
///     async fn add(&self, key: &str, value: String, _: Option<Duration>) -> Result<bool, CacheError> {
///         let mut values = self.values();
///
///         if values.contains_key(key) {
///             return Ok(false);
///         }
///
///         values.insert(key.into(), value);
///         Ok(true)
///     }
///
///     async fn delete(&self, key: &str) -> Result<(), CacheError> {
///         self.values().remove(key);
///         Ok(())
///     }
///
///     async fn truncate(&self) -> Result<(), CacheError> {
///         self.values().clear();
///         Ok(())
///     }
/// }
///
/// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
/// StoreFactory::create_driver("map", |_, _| Ok(MapDriver::default()));
/// Config::set("cache.stores.map", StoreConfig::new("map"))?;
///
/// let store = Cache::store("map")?;
///
/// store.set("a", 1).await?;
///
/// assert_eq!(store.get::<u64>("a").await?, Some(1));
/// # Ok::<(), athenna_common::Exception>(())
/// # })?;
/// # Ok::<(), athenna_common::Exception>(())
/// ```
pub trait Driver: Send + Sync + 'static {
    /// The text of the key. `None` when it is missing or expired.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot reach where it keeps the values.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{Driver, MemoryDriver, StoreConfig};
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let driver = MemoryDriver::new("docs-driver", &StoreConfig::memory())?;
    ///
    /// driver.set("get", "Ana".into(), None).await?;
    ///
    /// assert_eq!(driver.get("get").await?.as_deref(), Some("Ana"));
    /// # Ok::<(), athenna_cache::CacheError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn get(&self, key: &str) -> impl Future<Output = Result<Option<String>, CacheError>> + Send;

    /// If the key exists. By default, `get()`.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot reach where it keeps the values.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{Driver, MemoryDriver, StoreConfig};
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let driver = MemoryDriver::new("docs-driver", &StoreConfig::memory())?;
    ///
    /// driver.set("has", String::new(), None).await?;
    ///
    /// assert!(driver.has("has").await?);
    /// # Ok::<(), athenna_cache::CacheError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn has(&self, key: &str) -> impl Future<Output = Result<bool, CacheError>> + Send {
        async move { Ok(self.get(key).await?.is_some()) }
    }

    /// Keep the text in the key, replacing what it had. Without a TTL, it never expires.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot reach where it keeps the values.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{Driver, MemoryDriver, StoreConfig};
    /// use std::time::Duration;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let driver = MemoryDriver::new("docs-driver", &StoreConfig::memory())?;
    ///
    /// driver.set("set", "Ana".into(), Some(Duration::from_secs(60))).await?;
    /// # Ok::<(), athenna_cache::CacheError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn set(
        &self,
        key: &str,
        value: String,
        ttl: Option<Duration>,
    ) -> impl Future<Output = Result<(), CacheError>> + Send;

    /// Keep the text only when the key is missing, in one step that two callers cannot
    /// both win. `true` when this call kept it.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot reach where it keeps the values.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{Driver, MemoryDriver, StoreConfig};
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let driver = MemoryDriver::new("docs-driver", &StoreConfig::memory())?;
    ///
    /// assert!(driver.add("add", "Ana".into(), None).await?);
    /// assert!(!driver.add("add", "Lima".into(), None).await?);
    /// # Ok::<(), athenna_cache::CacheError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn add(
        &self,
        key: &str,
        value: String,
        ttl: Option<Duration>,
    ) -> impl Future<Output = Result<bool, CacheError>> + Send;

    /// Read the text of the key and delete it. By default, `get()` and `delete()`, so two
    /// callers may read the same text: `memory` and `redis` do it in one step.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot reach where it keeps the values.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{Driver, MemoryDriver, StoreConfig};
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let driver = MemoryDriver::new("docs-driver", &StoreConfig::memory())?;
    ///
    /// driver.set("pull", "Ana".into(), None).await?;
    ///
    /// assert_eq!(driver.pull("pull").await?.as_deref(), Some("Ana"));
    /// assert_eq!(driver.pull("pull").await?, None);
    /// # Ok::<(), athenna_cache::CacheError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn pull(&self, key: &str) -> impl Future<Output = Result<Option<String>, CacheError>> + Send {
        async move {
            let value = self.get(key).await?;

            self.delete(key).await?;
            Ok(value)
        }
    }

    /// Delete the key. A key that does not exist is not an error.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot reach where it keeps the values.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{Driver, MemoryDriver, StoreConfig};
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let driver = MemoryDriver::new("docs-driver", &StoreConfig::memory())?;
    ///
    /// driver.delete("delete").await?;
    /// # Ok::<(), athenna_cache::CacheError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn delete(&self, key: &str) -> impl Future<Output = Result<(), CacheError>> + Send;

    /// Delete every key of the store.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot reach where it keeps the values.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{Driver, MemoryDriver, StoreConfig};
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let driver = MemoryDriver::new("docs-driver", &StoreConfig::memory())?;
    ///
    /// driver.truncate().await?;
    /// # Ok::<(), athenna_cache::CacheError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn truncate(&self) -> impl Future<Output = Result<(), CacheError>> + Send;

    /// Delete the lock only when `owner` holds it, in one step. `true` when it was
    /// deleted. By default, [`CacheError::NotSupported`].
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot reach where it keeps the values, or does not release
    /// locks.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{Driver, MemoryDriver, StoreConfig};
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let driver = MemoryDriver::new("docs-driver", &StoreConfig::memory())?;
    ///
    /// driver.add("lock:docs", "owner-1".into(), None).await?;
    ///
    /// assert!(!driver.release_lock("lock:docs", "owner-2").await?);
    /// assert!(driver.release_lock("lock:docs", "owner-1").await?);
    /// # Ok::<(), athenna_cache::CacheError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn release_lock(
        &self,
        name: &str,
        owner: &str,
    ) -> impl Future<Output = Result<bool, CacheError>> + Send {
        let _ = (name, owner);
        async {
            Err(CacheError::NotSupported {
                driver: String::new(),
                method: "release_lock",
            })
        }
    }

    /// Close the connection of the driver, when it has one. The next call opens it again.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot close its connection.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{Driver, MemoryDriver, StoreConfig};
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let driver = MemoryDriver::new("docs-driver", &StoreConfig::memory())?;
    ///
    /// driver.close().await?;
    /// # Ok::<(), athenna_cache::CacheError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn close(&self) -> impl Future<Output = Result<(), CacheError>> + Send {
        async { Ok(()) }
    }
}

pub(crate) type Run<'a, T> = Pin<Box<dyn Future<Output = Result<T, CacheError>> + Send + 'a>>;

/// A [`Driver`] behind a pointer, so a store holds any of them.
pub(crate) trait DynDriver: Send + Sync {
    fn get<'a>(&'a self, key: &'a str) -> Run<'a, Option<String>>;
    fn has<'a>(&'a self, key: &'a str) -> Run<'a, bool>;
    fn set<'a>(&'a self, key: &'a str, value: String, ttl: Option<Duration>) -> Run<'a, ()>;
    fn add<'a>(&'a self, key: &'a str, value: String, ttl: Option<Duration>) -> Run<'a, bool>;
    fn pull<'a>(&'a self, key: &'a str) -> Run<'a, Option<String>>;
    fn delete<'a>(&'a self, key: &'a str) -> Run<'a, ()>;
    fn truncate(&self) -> Run<'_, ()>;
    fn release_lock<'a>(&'a self, name: &'a str, owner: &'a str) -> Run<'a, bool>;
    fn close(&self) -> Run<'_, ()>;
    fn as_any(&self) -> &dyn Any;
}

impl<D: Driver> DynDriver for D {
    fn get<'a>(&'a self, key: &'a str) -> Run<'a, Option<String>> {
        Box::pin(Driver::get(self, key))
    }

    fn has<'a>(&'a self, key: &'a str) -> Run<'a, bool> {
        Box::pin(Driver::has(self, key))
    }

    fn set<'a>(&'a self, key: &'a str, value: String, ttl: Option<Duration>) -> Run<'a, ()> {
        Box::pin(Driver::set(self, key, value, ttl))
    }

    fn add<'a>(&'a self, key: &'a str, value: String, ttl: Option<Duration>) -> Run<'a, bool> {
        Box::pin(Driver::add(self, key, value, ttl))
    }

    fn pull<'a>(&'a self, key: &'a str) -> Run<'a, Option<String>> {
        Box::pin(Driver::pull(self, key))
    }

    fn delete<'a>(&'a self, key: &'a str) -> Run<'a, ()> {
        Box::pin(Driver::delete(self, key))
    }

    fn truncate(&self) -> Run<'_, ()> {
        Box::pin(Driver::truncate(self))
    }

    fn release_lock<'a>(&'a self, name: &'a str, owner: &'a str) -> Run<'a, bool> {
        Box::pin(Driver::release_lock(self, name, owner))
    }

    fn close(&self) -> Run<'_, ()> {
        Box::pin(Driver::close(self))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

type Maker =
    Arc<dyn Fn(&str, &StoreConfig) -> Result<Arc<dyn DynDriver>, CacheError> + Send + Sync>;

/// The drivers, by name.
static DRIVERS: LazyLock<RwLock<BTreeMap<String, Maker>>> = LazyLock::new(|| {
    let mut drivers = BTreeMap::new();

    drivers.insert("memory".to_string(), maker(MemoryDriver::new));
    #[cfg(feature = "redis")]
    drivers.insert("redis".to_string(), maker(crate::drivers::RedisDriver::new));

    RwLock::new(drivers)
});

/// The drivers already built, by the name and the configuration of their store, so a
/// connection of Redis is opened once.
static CACHE: LazyLock<RwLock<HashMap<String, Arc<dyn DynDriver>>>> =
    LazyLock::new(Default::default);

/// The most drivers kept, so stores built with ever new options cannot fill the memory.
const CACHE_LIMIT: usize = 256;

/// Changes when a driver is created or the drivers built are forgotten, so the stores of
/// each thread are built again.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The stores of this thread, by the name asked, while the configuration and the drivers do
/// not change. `Cache::get()` takes no lock: with many threads, a shared lock costs
/// microseconds for each call.
#[derive(Default)]
struct Local {
    config: u64,
    generation: u64,
    stores: HashMap<String, Store>,
}

thread_local! {
    static LOCAL: RefCell<Local> = RefCell::default();
}

fn maker<D: Driver>(
    make: impl Fn(&str, &StoreConfig) -> Result<D, CacheError> + Send + Sync + 'static,
) -> Maker {
    Arc::new(move |store, config| Ok(Arc::new(make(store, config)?) as Arc<dyn DynDriver>))
}

/// Builds the driver of each store, once, and keeps the drivers of the project.
///
/// # Examples
///
/// ```
/// use athenna_cache::StoreFactory;
///
/// assert!(StoreFactory::available_drivers().contains(&"memory".to_string()));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct StoreFactory;

impl StoreFactory {
    /// The names of the drivers: `memory`, `redis` with its feature, and the ones of the
    /// project.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreFactory;
    ///
    /// println!("{:?}", StoreFactory::available_drivers());
    /// ```
    pub fn available_drivers() -> Vec<String> {
        DRIVERS
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    /// The names of the stores of `cache.stores`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreFactory;
    ///
    /// assert!(StoreFactory::available_stores().contains(&"memory".to_string()));
    /// ```
    pub fn available_stores() -> Vec<String> {
        Config::get::<CacheConfig>()
            .stores
            .keys()
            .cloned()
            .collect()
    }

    /// Create a driver, or replace one, by its name. The function builds it for each
    /// store, with the name of the store and its configuration.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{MemoryDriver, StoreFactory};
    ///
    /// StoreFactory::create_driver("local", MemoryDriver::new);
    ///
    /// assert!(StoreFactory::available_drivers().contains(&"local".to_string()));
    /// ```
    pub fn create_driver<D: Driver>(
        name: impl Into<String>,
        make: impl Fn(&str, &StoreConfig) -> Result<D, CacheError> + Send + Sync + 'static,
    ) {
        DRIVERS
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.into(), maker(make));
        Self::clear_cache();
    }

    /// The store of a name of `cache.stores`, with its driver. `default` is the store of
    /// `cache.default`.
    ///
    /// # Errors
    ///
    /// Fails with [`CacheError::NotConfigured`] when the store is not in the
    /// configuration, [`CacheError::DriverNotFound`] when its driver does not exist, or the
    /// error of the driver, as a URL of Redis that is not valid.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreFactory;
    ///
    /// assert_eq!(StoreFactory::fabricate("memory").unwrap().name(), "memory");
    /// assert!(StoreFactory::fabricate("nothing").is_err());
    /// ```
    pub fn fabricate(store: &str) -> Result<Store, CacheError> {
        let config = athenna_config::__private::version();
        let generation = GENERATION.load(Ordering::Acquire);
        let kept = LOCAL
            .try_with(|local| {
                let local = local.try_borrow().ok()?;

                match local.config == config && local.generation == generation {
                    true => local.stores.get(store).cloned(),
                    false => None,
                }
            })
            .ok()
            .flatten();

        if let Some(kept) = kept {
            return Ok(kept);
        }

        let built = Self::build(store)?;

        // At the end of the thread there is nothing to keep.
        let _ = LOCAL.try_with(|local| {
            let Ok(mut local) = local.try_borrow_mut() else {
                return;
            };

            if local.config != config || local.generation != generation {
                *local = Local {
                    config,
                    generation,
                    stores: HashMap::new(),
                };
            }

            if local.stores.len() >= CACHE_LIMIT {
                local.stores.clear();
            }

            local.stores.insert(store.to_string(), built.clone());
        });

        Ok(built)
    }

    /// The store of a name, from the configuration of now.
    fn build(store: &str) -> Result<Store, CacheError> {
        let cache = Config::get::<CacheConfig>();
        let name = match store {
            "default" => cache.default.as_str(),
            store => store,
        };
        let config = cache
            .stores
            .get(name)
            .ok_or_else(|| CacheError::NotConfigured { store: name.into() })?;

        Self::fabricate_with(name, config.clone())
    }

    /// The store of a name and a configuration, reusing the driver built for the same
    /// ones.
    pub(crate) fn fabricate_with(store: &str, config: StoreConfig) -> Result<Store, CacheError> {
        let options = with_exposed_secrets(|| serde_json::to_string(&config)).unwrap_or_default();
        let key = format!("{store}\n{options}");
        let cached = CACHE
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned();
        let driver = match cached {
            Some(driver) => driver,
            None => {
                let make = DRIVERS
                    .read()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get(&config.driver)
                    .cloned()
                    .ok_or_else(|| CacheError::DriverNotFound {
                        driver: config.driver.clone(),
                    })?;
                let driver = make(store, &config)?;
                let mut cache = CACHE.write().unwrap_or_else(PoisonError::into_inner);

                if cache.len() >= CACHE_LIMIT {
                    cache.clear();
                }

                cache.insert(key, driver.clone());
                driver
            }
        };

        Ok(Store::new(store, config, driver))
    }

    /// Forget the drivers built, so the next store builds its driver again. The values of
    /// `memory` stay.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::StoreFactory;
    ///
    /// StoreFactory::clear_cache();
    /// ```
    pub fn clear_cache() {
        CACHE
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }

    /// The drivers built, to close them.
    pub(crate) fn built() -> Vec<Arc<dyn DynDriver>> {
        CACHE
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }
}
