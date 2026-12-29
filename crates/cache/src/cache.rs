use std::future::Future;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::store::{Add, Remember, Set};
use crate::{CacheError, Lock, Store, StoreFactory};

/// The cache of the application, in the stores of `cache.stores`.
///
/// [`Cache::store()`] gives a store by its name. The other functions use the store of
/// `cache.default`, from `CACHE_STORE`.
///
/// # Examples
///
/// ```
/// use athenna_cache::prelude::*;
/// use athenna_common::prelude::*;
///
/// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
/// Cache::set("docs:cache", "Ana").ttl(10.minutes()).await?;
///
/// assert_eq!(Cache::get::<String>("docs:cache").await?.as_deref(), Some("Ana"));
/// # Ok::<(), athenna_common::Exception>(())
/// # })?;
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Cache;

impl Cache {
    /// The store of a name of `cache.stores`. `default` is the store of `cache.default`.
    ///
    /// # Errors
    ///
    /// Fails with [`CacheError::NotConfigured`] when the store is not in the
    /// configuration, [`CacheError::DriverNotFound`] when its driver does not exist, and
    /// with the error of its driver, as [`CacheError::InvalidOption`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::Cache;
    ///
    /// assert_eq!(Cache::store("memory").unwrap().name(), "memory");
    /// assert!(Cache::store("nothing").is_err());
    /// ```
    pub fn store(name: &str) -> Result<Store, CacheError> {
        StoreFactory::fabricate(name)
    }

    /// [`Store::get()`] of the default store.
    ///
    /// # Errors
    ///
    /// Fails when the default store cannot be built, the value does not convert to the
    /// type, or the driver fails.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_cache::CacheError> {
    /// use athenna_cache::Cache;
    ///
    /// let name = Cache::get::<String>("users:1:name").await?.unwrap_or_default();
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get<T: DeserializeOwned>(key: &str) -> Result<Option<T>, CacheError> {
        Self::store("default")?.get(key).await
    }

    /// [`Store::has()`] of the default store.
    ///
    /// # Errors
    ///
    /// Fails when the default store cannot be built or the driver fails.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_cache::CacheError> {
    /// use athenna_cache::Cache;
    ///
    /// if Cache::has("users:1").await? {
    ///     // ...
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn has(key: &str) -> Result<bool, CacheError> {
        Self::store("default")?.has(key).await
    }

    /// [`Store::set()`] of the default store. `.ttl()` chooses how long the value lives.
    /// `.await` runs it.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_cache::CacheError> {
    /// use athenna_cache::Cache;
    /// use athenna_common::prelude::*;
    ///
    /// Cache::set("users:1:name", "Ana").ttl(1.hours()).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn set(key: &str, value: impl Serialize) -> Set {
        Set::of(Self::store("default"), key, value)
    }

    /// [`Store::add()`] of the default store: keeps the value only when the key is
    /// missing. `.ttl()` chooses how long it lives. `.await` runs it.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_cache::CacheError> {
    /// use athenna_cache::Cache;
    /// use athenna_common::prelude::*;
    ///
    /// if Cache::add("orders:1:paid", true).ttl(1.days()).await? {
    ///     // Only the first webhook of the payment gets here...
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn add(key: &str, value: impl Serialize) -> Add {
        Add::of(Self::store("default"), key, value)
    }

    /// [`Store::pull()`] of the default store: reads the value and deletes it.
    ///
    /// # Errors
    ///
    /// Fails when the default store cannot be built, the value does not convert to the
    /// type, or the driver fails.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_cache::CacheError> {
    /// use athenna_cache::Cache;
    ///
    /// let code = Cache::pull::<String>("login:ana@example.com").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn pull<T: DeserializeOwned>(key: &str) -> Result<Option<T>, CacheError> {
        Self::store("default")?.pull(key).await
    }

    /// [`Store::delete()`] of the default store.
    ///
    /// # Errors
    ///
    /// Fails when the default store cannot be built or the driver fails.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_cache::CacheError> {
    /// use athenna_cache::Cache;
    ///
    /// Cache::delete("users:1").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn delete(key: &str) -> Result<(), CacheError> {
        Self::store("default")?.delete(key).await
    }

    /// [`Store::truncate()`] of the default store: deletes every key of it.
    ///
    /// # Errors
    ///
    /// Fails when the default store cannot be built or the driver fails.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_cache::CacheError> {
    /// use athenna_cache::Cache;
    ///
    /// Cache::truncate().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn truncate() -> Result<(), CacheError> {
        Self::store("default")?.truncate().await
    }

    /// [`Store::remember()`] of the default store: the value of the key or, when it is
    /// missing, the value of the function, which is kept. `.ttl()` chooses how long it
    /// lives. `.await` runs it.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_common::Exception> {
    /// use athenna_cache::Cache;
    /// use athenna_common::prelude::*;
    ///
    /// let total: u64 = Cache::remember("orders:total", || async { Ok::<_, Exception>(42) })
    ///     .ttl(10.minutes())
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn remember<'a, T, E, F, Fut>(key: &str, function: F) -> Remember<'a, F>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        Remember::of(Self::store("default"), key, function)
    }

    /// [`Store::lock()`] of the default store: a lock that one owner holds at a time, for
    /// `ttl` at most.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_cache::CacheError> {
    /// use athenna_cache::Cache;
    /// use athenna_common::prelude::*;
    ///
    /// let lock = Cache::lock("reports:daily", 5.minutes());
    ///
    /// if lock.acquire().await? {
    ///     // ...
    ///     lock.release().await?;
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn lock(name: &str, ttl: Duration) -> Lock {
        Lock::new(Self::store("default"), name, ttl)
    }

    /// Close the connections of every store built, as the ones of `redis`. The shutdown of
    /// the application runs it. The next command opens them again.
    ///
    /// # Errors
    ///
    /// Fails with the first error of a driver that cannot close its connection, after
    /// trying them all.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_cache::CacheError> {
    /// use athenna_cache::Cache;
    ///
    /// Cache::close_all().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn close_all() -> Result<(), CacheError> {
        let mut failure = None;

        for driver in StoreFactory::built() {
            if let Err(error) = driver.close().await {
                failure.get_or_insert(error);
            }
        }

        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}
