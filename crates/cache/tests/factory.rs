//! The stores of the configuration, the default store and the drivers of a project.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use athenna_cache::prelude::*;
use athenna_cache::{Driver, MemoryDriver, StoreFactory};
use athenna_common::Exception;
use athenna_config::Config;

#[test]
fn the_drivers_of_the_crate_are_available() {
    let drivers = StoreFactory::available_drivers();

    assert!(drivers.contains(&"memory".to_string()));
    assert_eq!(
        drivers.contains(&"redis".to_string()),
        cfg!(feature = "redis")
    );
}

#[test]
fn the_stores_of_the_configuration_are_available() {
    Config::set("cache.stores.sessions", StoreConfig::memory()).unwrap();

    let stores = StoreFactory::available_stores();

    assert!(stores.contains(&"memory".to_string()));
    assert!(stores.contains(&"sessions".to_string()));
    assert_eq!(
        stores.contains(&"redis".to_string()),
        cfg!(feature = "redis")
    );
}

#[test]
fn a_store_has_the_driver_of_its_configuration() {
    let store = StoreFactory::fabricate("memory").unwrap();

    assert_eq!(store.name(), "memory");
    assert!(store.driver::<MemoryDriver>().is_some());
}

#[cfg(feature = "redis")]
#[test]
fn a_store_redis_has_the_driver_redis() {
    let store = StoreFactory::fabricate("redis").unwrap();

    assert!(store.driver::<athenna_cache::RedisDriver>().is_some());
    assert!(store.driver::<MemoryDriver>().is_none());
}

#[cfg(feature = "redis")]
#[test]
fn a_driver_is_built_once_for_the_same_configuration() {
    let first = Cache::store("redis").unwrap();
    let second = Cache::store("redis").unwrap();
    let driver = |store: &Store| store.driver::<athenna_cache::RedisDriver>().unwrap() as *const _;

    assert_eq!(driver(&first), driver(&second));
}

#[test]
fn a_store_that_is_not_in_the_configuration_fails() {
    let error = StoreFactory::fabricate("files").unwrap_err();

    assert_eq!(
        error,
        CacheError::NotConfigured {
            store: "files".into()
        }
    );
    assert_eq!(
        Exception::from(error).code,
        "E_NOT_IMPLEMENTED_CONFIG_ERROR"
    );
}

#[test]
fn a_driver_that_does_not_exist_fails() {
    Config::set("cache.stores.files", StoreConfig::new("files")).unwrap();

    let error = Cache::store("files").unwrap_err();

    assert_eq!(
        error,
        CacheError::DriverNotFound {
            driver: "files".into()
        }
    );
    assert_eq!(Exception::from(error).code, "E_NOT_FOUND_DRIVER_ERROR");
}

#[tokio::test]
async fn the_functions_of_cache_use_the_default_store() {
    Config::set("cache.stores.sessions", StoreConfig::memory()).unwrap();
    Config::set("cache.default", "sessions").unwrap();

    Cache::set("name", "Ana").await.unwrap();

    let sessions = Cache::store("sessions").unwrap();

    assert_eq!(Cache::store("default").unwrap().name(), "sessions");
    assert_eq!(
        sessions.get::<String>("name").await.unwrap().as_deref(),
        Some("Ana")
    );
    assert!(!Cache::store("memory").unwrap().has("name").await.unwrap());
    assert!(Cache::has("name").await.unwrap());
    assert!(!Cache::add("name", "Lima").await.unwrap());
    assert_eq!(
        Cache::pull::<String>("name").await.unwrap().as_deref(),
        Some("Ana")
    );

    Cache::set("count", 1).await.unwrap();
    Cache::delete("count").await.unwrap();
    assert_eq!(Cache::get::<u64>("count").await.unwrap(), None);

    Cache::set("count", 1).await.unwrap();
    Cache::truncate().await.unwrap();
    assert!(!sessions.has("count").await.unwrap());
}

#[tokio::test]
async fn a_default_store_that_is_not_configured_fails_on_each_function() {
    Config::set("cache.default", "files").unwrap();

    let not_configured = CacheError::NotConfigured {
        store: "files".into(),
    };

    assert_eq!(Cache::get::<String>("a").await.unwrap_err(), not_configured);
    assert_eq!(Cache::set("a", 1).await.unwrap_err(), not_configured);
    assert_eq!(Cache::add("a", 1).await.unwrap_err(), not_configured);
    assert_eq!(
        Cache::lock("a", Duration::from_secs(1))
            .acquire()
            .await
            .unwrap_err(),
        not_configured
    );
    assert!(
        Cache::remember("a", || async { Ok::<_, Exception>(1) })
            .await
            .is_err()
    );
}

/// Keeps the values in a map, without TTL and without locks.
#[derive(Default)]
struct MapDriver {
    values: Mutex<HashMap<String, String>>,
}

impl MapDriver {
    fn values(&self) -> MutexGuard<'_, HashMap<String, String>> {
        self.values.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Driver for MapDriver {
    async fn get(&self, key: &str) -> Result<Option<String>, CacheError> {
        Ok(self.values().get(key).cloned())
    }

    async fn set(&self, key: &str, value: String, _: Option<Duration>) -> Result<(), CacheError> {
        self.values().insert(key.into(), value);
        Ok(())
    }

    async fn add(&self, key: &str, value: String, _: Option<Duration>) -> Result<bool, CacheError> {
        let mut values = self.values();

        if values.contains_key(key) {
            return Ok(false);
        }

        values.insert(key.into(), value);
        Ok(true)
    }

    async fn delete(&self, key: &str) -> Result<(), CacheError> {
        self.values().remove(key);
        Ok(())
    }

    async fn truncate(&self) -> Result<(), CacheError> {
        self.values().clear();
        Ok(())
    }
}

#[tokio::test]
async fn a_driver_of_the_project_works_with_the_functions_of_cache() {
    StoreFactory::create_driver("map", |_, _| Ok(MapDriver::default()));
    Config::set("cache.stores.map", StoreConfig::new("map")).unwrap();
    Config::set("cache.default", "map").unwrap();

    Cache::set("name", "Ana").await.unwrap();

    assert!(StoreFactory::available_drivers().contains(&"map".to_string()));
    assert!(Cache::store("map").unwrap().driver::<MapDriver>().is_some());
    assert_eq!(
        Cache::get::<String>("name").await.unwrap().as_deref(),
        Some("Ana")
    );
    // `has()` and `pull()` come from `get()` and `delete()`.
    assert!(Cache::has("name").await.unwrap());
    assert_eq!(
        Cache::pull::<String>("name").await.unwrap().as_deref(),
        Some("Ana")
    );
    assert!(!Cache::has("name").await.unwrap());
}

#[tokio::test]
async fn a_driver_without_locks_says_it_cannot_release_them() {
    StoreFactory::create_driver("map", |_, _| Ok(MapDriver::default()));
    Config::set("cache.stores.map", StoreConfig::new("map")).unwrap();

    let store = Cache::store("map").unwrap();
    let lock = store.lock("invoices", Duration::from_secs(5));

    assert!(lock.acquire().await.unwrap());
    assert_eq!(
        lock.release().await.unwrap_err(),
        CacheError::NotSupported {
            driver: "map".into(),
            method: "release_lock",
        }
    );

    // The work of `get()` is done, so its value comes back: the lock expires by itself.
    let other = store.lock("reports", Duration::from_secs(5));

    assert_eq!(
        other.get(|| async { Ok::<_, Exception>(3) }).await.unwrap(),
        Some(3)
    );
}

#[test]
fn the_options_of_a_driver_of_the_project_are_read() {
    StoreFactory::create_driver("map", |_, config: &StoreConfig| {
        assert_eq!(config.read_option::<u16>("pool_size"), Some(8));
        Ok(MapDriver::default())
    });
    Config::set(
        "cache.stores.map",
        StoreConfig::new("map").option("pool_size", 8),
    )
    .unwrap();

    assert!(Cache::store("map").is_ok());
}
