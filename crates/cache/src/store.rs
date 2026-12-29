use std::collections::HashMap;
use std::fmt;
use std::future::{Future, IntoFuture};
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};
use std::time::Duration;

use athenna_common::Exception;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::driver::DynDriver;
use crate::value::{decode, encode};
use crate::{CacheError, Driver, Lock, StoreConfig, StoreFactory};

/// What `.await` runs for an action of a store.
pub(crate) type Action<T> = Pin<Box<dyn Future<Output = Result<T, CacheError>> + Send>>;

macro_rules! into_future {
    ($action:ty, $output:ty) => {
        impl IntoFuture for $action {
            type Output = Result<$output, CacheError>;
            type IntoFuture = Action<$output>;

            fn into_future(self) -> Self::IntoFuture {
                Box::pin(self.run())
            }
        }
    };
}

/// A store of `cache.stores`, with its driver, from `Cache::store()`. Cloning it is cheap.
///
/// The values have a type: any value that `serde` writes, read back as the type asked. A
/// text is kept as it is and any other value as JSON.
///
/// # Examples
///
/// ```
/// use athenna_cache::prelude::*;
///
/// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
/// let store = Cache::store("memory")?;
///
/// store.set("docs:store", 42).await?;
///
/// assert_eq!(store.get::<u64>("docs:store").await?, Some(42));
/// # Ok::<(), athenna_common::Exception>(())
/// # })?;
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[derive(Clone)]
pub struct Store {
    name: Arc<str>,
    config: Arc<StoreConfig>,
    driver: Arc<dyn DynDriver>,
}

impl fmt::Debug for Store {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Store")
            .field("name", &self.name)
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl Store {
    pub(crate) fn new(name: &str, config: StoreConfig, driver: Arc<dyn DynDriver>) -> Self {
        Self {
            name: Arc::from(name),
            config: Arc::new(config),
            driver,
        }
    }

    /// The name of the store, as `redis`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    ///
    /// assert_eq!(Cache::store("memory").unwrap().name(), "memory");
    /// ```
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The configuration of the store.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    ///
    /// assert_eq!(Cache::store("memory").unwrap().config().driver, "memory");
    /// ```
    pub fn config(&self) -> &StoreConfig {
        &self.config
    }

    /// The driver of the store with its type, for what the cache does not do, as the
    /// connection of [`RedisDriver`](crate::RedisDriver). `None` when it is of another
    /// type.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_cache::MemoryDriver;
    ///
    /// assert!(Cache::store("memory").unwrap().driver::<MemoryDriver>().is_some());
    /// ```
    pub fn driver<D: Driver>(&self) -> Option<&D> {
        self.driver.as_any().downcast_ref()
    }

    /// The same store with other options, as another prefix. The store of the
    /// configuration does not change.
    ///
    /// # Errors
    ///
    /// Fails when the driver refuses the new options.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use std::time::Duration;
    ///
    /// let store = Cache::store("memory").unwrap();
    /// let short = store.with_options(|config| config.ttl(Duration::from_secs(5))).unwrap();
    ///
    /// assert_eq!(short.config().ttl, Some(Duration::from_secs(5)));
    /// assert_eq!(store.config().ttl, None);
    /// ```
    pub fn with_options(
        &self,
        change: impl FnOnce(StoreConfig) -> StoreConfig,
    ) -> Result<Self, CacheError> {
        StoreFactory::fabricate_with(&self.name, change(StoreConfig::clone(&self.config)))
    }

    /// The value of the key, as the type asked. `None` when it is missing or expired.
    ///
    /// # Errors
    ///
    /// Fails with [`CacheError::Decode`] when the value does not convert to the type, or
    /// when the driver fails, as when Redis is down.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let store = Cache::store("memory")?;
    ///
    /// store.set("docs:get", "Ana").await?;
    ///
    /// assert_eq!(store.get::<String>("docs:get").await?.as_deref(), Some("Ana"));
    /// assert_eq!(store.get::<String>("docs:missing").await?, None);
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub async fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, CacheError> {
        match self.text(key).await? {
            Some(text) => decode(key, text).map(Some),
            None => Ok(None),
        }
    }

    /// If the key exists, even with an empty value.
    ///
    /// # Errors
    ///
    /// Fails when the driver fails, as when Redis is down.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let store = Cache::store("memory")?;
    ///
    /// store.set("docs:has", "").await?;
    ///
    /// assert!(store.has("docs:has").await?);
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub async fn has(&self, key: &str) -> Result<bool, CacheError> {
        if !self.config.is_enabled() {
            return Ok(false);
        }

        self.driver
            .has(key)
            .await
            .map_err(|error| self.named(error))
    }

    /// Keep the value in the key, replacing what it had. `.ttl()` chooses how long it
    /// lives; without it, the `ttl` of the store, and without both it never expires.
    /// `.await` runs it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let store = Cache::store("memory")?;
    ///
    /// store.set("docs:set", vec![1, 2, 3]).ttl(10.minutes()).await?;
    ///
    /// assert_eq!(store.get::<Vec<u8>>("docs:set").await?, Some(vec![1, 2, 3]));
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn set(&self, key: &str, value: impl Serialize) -> Set {
        Set::of(Ok(self.clone()), key, value)
    }

    /// Keep the value only when the key is missing, in one step that two requests, or two
    /// servers, cannot both win. `true` when this call kept it. `.ttl()` chooses how long
    /// it lives. `.await` runs it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let store = Cache::store("memory")?;
    ///
    /// assert!(store.add("docs:add", "1").ttl(2.hours()).await?);
    /// assert!(!store.add("docs:add", "1").ttl(2.hours()).await?);
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn add(&self, key: &str, value: impl Serialize) -> Add {
        Add::of(Ok(self.clone()), key, value)
    }

    /// Read the value of the key and delete it, in one step: two requests never read the
    /// same value, as an invite used once.
    ///
    /// # Errors
    ///
    /// Fails with [`CacheError::Decode`] when the value does not convert to the type, or
    /// when the driver fails. The key is deleted even when the value does not convert.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let store = Cache::store("memory")?;
    ///
    /// store.set("docs:pull", "token").await?;
    ///
    /// assert_eq!(store.pull::<String>("docs:pull").await?.as_deref(), Some("token"));
    /// assert_eq!(store.pull::<String>("docs:pull").await?, None);
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub async fn pull<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, CacheError> {
        if !self.config.is_enabled() {
            return Ok(None);
        }

        let text = self
            .driver
            .pull(key)
            .await
            .map_err(|error| self.named(error))?;

        tracing::debug!(store = %self.name, key, "Cache key pulled");

        match text {
            Some(text) => decode(key, text).map(Some),
            None => Ok(None),
        }
    }

    /// Delete the key. A key that does not exist is not an error.
    ///
    /// # Errors
    ///
    /// Fails when the driver fails, as when Redis is down.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let store = Cache::store("memory")?;
    ///
    /// store.set("docs:delete", 1).await?;
    /// store.delete("docs:delete").await?;
    ///
    /// assert!(!store.has("docs:delete").await?);
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub async fn delete(&self, key: &str) -> Result<(), CacheError> {
        if !self.config.is_enabled() {
            return Ok(());
        }

        self.driver
            .delete(key)
            .await
            .map_err(|error| self.named(error))?;
        tracing::debug!(store = %self.name, key, "Cache key forgotten");
        Ok(())
    }

    /// Delete every key of the store. In `redis`, the keys of its prefix, or every key of
    /// the database when it has no prefix: keep the cache in a database of its own.
    ///
    /// # Errors
    ///
    /// Fails when the driver fails, as when Redis is down.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let store = Cache::store("memory")?;
    ///
    /// store.set("docs:truncate", 1).await?;
    /// store.truncate().await?;
    ///
    /// assert!(!store.has("docs:truncate").await?);
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub async fn truncate(&self) -> Result<(), CacheError> {
        if !self.config.is_enabled() {
            return Ok(());
        }

        self.driver
            .truncate()
            .await
            .map_err(|error| self.named(error))?;
        tracing::debug!(store = %self.name, "Cache flushed");
        Ok(())
    }

    /// The value of the key or, when it is missing, the value of the function, which is
    /// kept. `.ttl()` chooses how long it lives. `.await` runs it.
    ///
    /// When the function fails, nothing is kept and its error comes back. A value that
    /// does not convert to the type counts as missing. When many requests of the same
    /// program miss the key at once, only one runs the function and the others wait for its
    /// value; to run it once among many servers, use [`Store::lock()`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let store = Cache::store("memory")?;
    /// let count: u64 = store
    ///     .remember("docs:remember", || async { Ok::<_, Exception>(42) })
    ///     .ttl(10.minutes())
    ///     .await?;
    ///
    /// assert_eq!(count, 42);
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn remember<'a, T, E, F, Fut>(&self, key: &str, function: F) -> Remember<'a, F>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        Remember::of(Ok(self.clone()), key, function)
    }

    /// A lock of this store, which lives `ttl` at most: one owner holds it at a time, even
    /// among many servers when the store is `redis`. See [`Lock`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let lock = Cache::store("memory")?.lock("docs:lock", 10.seconds());
    ///
    /// if lock.acquire().await? {
    ///     // Only one request runs this...
    ///
    ///     lock.release().await?;
    /// }
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn lock(&self, name: &str, ttl: Duration) -> Lock {
        Lock::new(Ok(self.clone()), name, ttl)
    }

    /// Close the connection of the store, when its driver has one, as `redis`. The next
    /// command opens it again.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot close its connection.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// Cache::store("memory")?.close().await?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub async fn close(&self) -> Result<(), CacheError> {
        self.driver.close().await.map_err(|error| self.named(error))
    }

    /// The text of the key, logged as a hit or a miss. `None` when the store is off.
    async fn text(&self, key: &str) -> Result<Option<String>, CacheError> {
        if !self.config.is_enabled() {
            return Ok(None);
        }

        let text = self
            .driver
            .get(key)
            .await
            .map_err(|error| self.named(error))?;

        match text.is_some() {
            true => tracing::debug!(store = %self.name, key, "Cache hit"),
            false => tracing::debug!(store = %self.name, key, "Cache missed"),
        }

        Ok(text)
    }

    /// Keep the text in the key, with the TTL of the call or of the store.
    async fn write(
        &self,
        key: &str,
        text: String,
        ttl: Option<Duration>,
    ) -> Result<(), CacheError> {
        if !self.config.is_enabled() {
            return Ok(());
        }

        self.driver
            .set(key, text, ttl.or(self.config.ttl))
            .await
            .map_err(|error| self.named(error))?;
        tracing::debug!(store = %self.name, key, "Cache key written");
        Ok(())
    }

    /// Keep the text when the key is missing. A store that is off keeps nothing and
    /// answers as for a missing key.
    pub(crate) async fn put_new(
        &self,
        key: &str,
        text: String,
        ttl: Option<Duration>,
    ) -> Result<bool, CacheError> {
        if !self.config.is_enabled() {
            return Ok(true);
        }

        self.driver
            .add(key, text, ttl.or(self.config.ttl))
            .await
            .map_err(|error| self.named(error))
    }

    /// Delete the lock when the owner holds it. A store that is off holds no lock.
    pub(crate) async fn release(&self, name: &str, owner: &str) -> Result<bool, CacheError> {
        if !self.config.is_enabled() {
            return Ok(true);
        }

        self.driver
            .release_lock(name, owner)
            .await
            .map_err(|error| self.named(error))
    }

    /// The error of the driver, with the name of the driver when it has none.
    fn named(&self, error: CacheError) -> CacheError {
        match error {
            CacheError::NotSupported { driver, method } if driver.is_empty() => {
                CacheError::NotSupported {
                    driver: self.config.driver.clone(),
                    method,
                }
            }
            error => error,
        }
    }
}

/// Keeps a value, from [`Store::set()`] or `Cache::set()`. `.await` runs it.
#[derive(Debug)]
#[must_use = "a set does nothing until it is awaited"]
pub struct Set {
    store: Result<Store, CacheError>,
    key: String,
    value: Result<String, CacheError>,
    ttl: Option<Duration>,
}

impl Set {
    pub(crate) fn of(store: Result<Store, CacheError>, key: &str, value: impl Serialize) -> Self {
        Self {
            store,
            key: key.to_string(),
            value: encode(key, value),
            ttl: None,
        }
    }

    /// How long the value lives. Without it, the `ttl` of the store, and without both it
    /// never expires.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// Cache::store("memory")?.set("docs:ttl", 1).ttl(30.seconds()).await?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn ttl(mut self, ttl: Duration) -> Self {
        self.ttl = Some(ttl);
        self
    }

    async fn run(self) -> Result<(), CacheError> {
        self.store?.write(&self.key, self.value?, self.ttl).await
    }
}

into_future!(Set, ());

/// Keeps a value only when the key is missing, from [`Store::add()`] or `Cache::add()`.
/// `.await` runs it.
#[derive(Debug)]
#[must_use = "an add does nothing until it is awaited"]
pub struct Add {
    store: Result<Store, CacheError>,
    key: String,
    value: Result<String, CacheError>,
    ttl: Option<Duration>,
}

impl Add {
    pub(crate) fn of(store: Result<Store, CacheError>, key: &str, value: impl Serialize) -> Self {
        Self {
            store,
            key: key.to_string(),
            value: encode(key, value),
            ttl: None,
        }
    }

    /// How long the value lives. Without it, the `ttl` of the store, and without both it
    /// never expires.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let started = Cache::store("memory")?.add("docs:add-ttl", true).ttl(10.minutes()).await?;
    ///
    /// assert!(started);
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn ttl(mut self, ttl: Duration) -> Self {
        self.ttl = Some(ttl);
        self
    }

    async fn run(self) -> Result<bool, CacheError> {
        let store = self.store?;
        let added = store.put_new(&self.key, self.value?, self.ttl).await?;

        if added {
            tracing::debug!(store = %store.name, key = %self.key, "Cache key written");
        }

        Ok(added)
    }
}

into_future!(Add, bool);

/// The gates of the keys that a `remember()` is filling, by store and key, so the other
/// calls of the same program wait for its value.
static FLIGHTS: LazyLock<Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Default::default);

/// The gate of a key, shared by the calls that fill it at the same time.
fn gate(store: &str, key: &str) -> Arc<tokio::sync::Mutex<()>> {
    let mut flights = FLIGHTS.lock().unwrap_or_else(PoisonError::into_inner);
    let name = format!("{store}\n{key}");

    if let Some(gate) = flights.get(&name).and_then(Weak::upgrade) {
        return gate;
    }

    // The gates of keys already filled have no owner: forget them before the map grows.
    if flights.len() >= 1024 {
        flights.retain(|_, gate| gate.strong_count() > 0);
    }

    let gate = Arc::new(tokio::sync::Mutex::new(()));

    flights.insert(name, Arc::downgrade(&gate));
    gate
}

/// Reads a value or keeps the one of a function, from [`Store::remember()`] or
/// `Cache::remember()`. `.await` runs it.
#[must_use = "a remember does nothing until it is awaited"]
pub struct Remember<'a, F> {
    store: Result<Store, CacheError>,
    key: String,
    function: F,
    ttl: Option<Duration>,
    // The function may borrow what lives `'a`, as `&self` of a service.
    borrow: PhantomData<&'a ()>,
}

impl<F> fmt::Debug for Remember<'_, F> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Remember")
            .field("key", &self.key)
            .field("ttl", &self.ttl)
            .finish_non_exhaustive()
    }
}

impl<F> Remember<'_, F> {
    pub(crate) fn of(store: Result<Store, CacheError>, key: &str, function: F) -> Self {
        Self {
            store,
            key: key.to_string(),
            function,
            ttl: None,
            borrow: PhantomData,
        }
    }

    /// How long the value of the function lives. Without it, the `ttl` of the store, and
    /// without both it never expires.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let name: String = Cache::store("memory")?
    ///     .remember("docs:remember-ttl", || async { Ok::<_, Exception>("Ana".to_string()) })
    ///     .ttl(1.hours())
    ///     .await?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn ttl(mut self, ttl: Duration) -> Self {
        self.ttl = Some(ttl);
        self
    }
}

impl<'a, T, E, F, Fut> Remember<'a, F>
where
    T: Serialize + DeserializeOwned + Send + 'a,
    E: Into<Exception> + 'a,
    F: FnOnce() -> Fut + Send + 'a,
    Fut: Future<Output = Result<T, E>> + Send + 'a,
{
    async fn run(self) -> Result<T, Exception> {
        let store = self.store?;

        if let Some(value) = cached(&store, &self.key).await? {
            return Ok(value);
        }

        let gate = gate(&store.name, &self.key);
        let _filling = gate.lock().await;

        // Another call may have filled the key while this one waited.
        if let Some(value) = cached(&store, &self.key).await? {
            return Ok(value);
        }

        let value = (self.function)().await.map_err(Into::into)?;
        let text = encode(&self.key, &value)?;

        store.write(&self.key, text, self.ttl).await?;
        Ok(value)
    }
}

/// The value of the key for `remember()`: one that does not convert counts as missing.
async fn cached<T: DeserializeOwned>(store: &Store, key: &str) -> Result<Option<T>, CacheError> {
    Ok(store
        .text(key)
        .await?
        .and_then(|text| decode(key, text).ok()))
}

impl<'a, T, E, F, Fut> IntoFuture for Remember<'a, F>
where
    T: Serialize + DeserializeOwned + Send + 'a,
    E: Into<Exception> + 'a,
    F: FnOnce() -> Fut + Send + 'a,
    Fut: Future<Output = Result<T, E>> + Send + 'a,
{
    type Output = Result<T, Exception>;
    type IntoFuture = Pin<Box<dyn Future<Output = Result<T, Exception>> + Send + 'a>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.run())
    }
}
