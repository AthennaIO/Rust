use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use moka::Expiry;
use moka::future::Cache;
use moka::ops::compute::{CompResult, Op};
use moka::policy::EvictionPolicy;

use crate::{CacheError, Driver, StoreConfig};

/// How many values a store keeps when it has no `max_items`.
const MAX_ITEMS: u64 = 1000;

/// A value of the memory, with how long it lives.
#[derive(Debug, Clone)]
struct Entry {
    value: String,
    ttl: Option<Duration>,
}

/// Each value expires after its own TTL.
struct Ttl;

impl Expiry<String, Entry> for Ttl {
    fn expire_after_create(&self, _: &String, entry: &Entry, _: Instant) -> Option<Duration> {
        entry.ttl
    }

    fn expire_after_update(
        &self,
        _: &String,
        entry: &Entry,
        _: Instant,
        _: Option<Duration>,
    ) -> Option<Duration> {
        entry.ttl
    }
}

/// The values of a store, with the most values it keeps.
type Values = (u64, Cache<String, Entry>);

/// The values of each store, by its name, so they stay when the store changes its options.
static STORES: LazyLock<Mutex<HashMap<String, Values>>> = LazyLock::new(Default::default);

/// Keeps the values in the memory of the program, for a store `memory`.
///
/// When it is full, the value used the longest time ago leaves: a value just written is
/// always kept. Each store has its own values, kept while the program runs, so a test that
/// points a store to `memory` starts with it empty.
///
/// # Examples
///
/// ```
/// use athenna_cache::{MemoryDriver, StoreConfig};
///
/// let driver = MemoryDriver::new("memory", &StoreConfig::memory()).unwrap();
/// ```
#[derive(Debug, Clone)]
pub struct MemoryDriver {
    values: Cache<String, Entry>,
    max_entry_size: Option<u64>,
}

impl MemoryDriver {
    /// The driver of a store, with the values of its name.
    ///
    /// # Errors
    ///
    /// It never fails: it returns a `Result` as every driver.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{MemoryDriver, StoreConfig};
    ///
    /// assert!(MemoryDriver::new("sessions", &StoreConfig::memory().max_items(10)).is_ok());
    /// ```
    pub fn new(store: &str, config: &StoreConfig) -> Result<Self, CacheError> {
        let capacity = config.max_items.unwrap_or(MAX_ITEMS);
        let mut stores = STORES.lock().unwrap_or_else(PoisonError::into_inner);
        let values = match stores.get(store) {
            Some((kept, values)) if *kept == capacity => values.clone(),
            _ => {
                let values = Cache::builder()
                    .max_capacity(capacity)
                    .eviction_policy(EvictionPolicy::lru())
                    .expire_after(Ttl)
                    .build();

                stores.insert(store.to_string(), (capacity, values.clone()));
                values
            }
        };

        Ok(Self {
            values,
            max_entry_size: config.max_entry_size,
        })
    }

    /// If the value is bigger than `max_entry_size`.
    fn too_big(&self, value: &str) -> bool {
        self.max_entry_size
            .is_some_and(|max| value.len() as u64 > max)
    }
}

impl Driver for MemoryDriver {
    async fn get(&self, key: &str) -> Result<Option<String>, CacheError> {
        Ok(self.values.get(key).await.map(|entry| entry.value))
    }

    async fn set(&self, key: &str, value: String, ttl: Option<Duration>) -> Result<(), CacheError> {
        // A value too big is not kept, and neither is the old one, which is no longer the
        // value of the key.
        if self.too_big(&value) {
            self.values.invalidate(key).await;
            return Ok(());
        }

        self.values
            .insert(key.to_string(), Entry { value, ttl })
            .await;
        Ok(())
    }

    async fn add(
        &self,
        key: &str,
        value: String,
        ttl: Option<Duration>,
    ) -> Result<bool, CacheError> {
        if self.too_big(&value) {
            return Ok(false);
        }

        let entry = self
            .values
            .entry(key.to_string())
            .or_insert_with(async move { Entry { value, ttl } })
            .await;

        Ok(entry.is_fresh())
    }

    async fn pull(&self, key: &str) -> Result<Option<String>, CacheError> {
        // `remove()` of moka gives back a value even when it expired or was truncated: the
        // computation sees only the values alive.
        let result = self
            .values
            .entry(key.to_string())
            .and_compute_with(|entry| {
                std::future::ready(match entry {
                    Some(_) => Op::Remove,
                    None => Op::Nop,
                })
            })
            .await;

        match result {
            CompResult::Removed(entry) => Ok(Some(entry.into_value().value)),
            _ => Ok(None),
        }
    }

    async fn delete(&self, key: &str) -> Result<(), CacheError> {
        self.values.invalidate(key).await;
        Ok(())
    }

    async fn truncate(&self) -> Result<(), CacheError> {
        self.values.invalidate_all();
        Ok(())
    }

    async fn release_lock(&self, name: &str, owner: &str) -> Result<bool, CacheError> {
        let owner = owner.to_string();
        let result = self
            .values
            .entry(name.to_string())
            .and_compute_with(|entry| {
                let held = entry.is_some_and(|entry| entry.into_value().value == owner);

                std::future::ready(match held {
                    true => Op::Remove,
                    false => Op::Nop,
                })
            })
            .await;

        Ok(matches!(result, CompResult::Removed(_)))
    }
}
