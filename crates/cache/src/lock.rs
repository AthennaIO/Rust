use std::future::Future;
use std::time::{Duration, Instant};

use athenna_common::{Exception, Uuid};

use crate::{CacheError, Store};

/// How long `block()` waits between two tries.
const RETRY: Duration = Duration::from_millis(100);

/// A lock of a store, from `Cache::lock()` or [`Store::lock()`]: one owner holds it at a
/// time, even among many servers when the store is `redis`.
///
/// Each lock has its own owner, a random id, so only it releases what it acquired. The
/// lock lives its `ttl` at most, so a server that dies holding it never holds it forever:
/// choose a `ttl` longer than the work. Its key is `lock:` and its name.
///
/// # Examples
///
/// ```
/// use athenna_cache::prelude::*;
/// use athenna_common::prelude::*;
///
/// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
/// let lock = Cache::lock("docs:invoices", 10.seconds());
///
/// if lock.acquire().await? {
///     // Only one request sends the invoices...
///
///     lock.release().await?;
/// }
/// # Ok::<(), athenna_common::Exception>(())
/// # })?;
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[derive(Debug, Clone)]
pub struct Lock {
    store: Result<Store, CacheError>,
    name: String,
    owner: String,
    ttl: Duration,
}

impl Lock {
    pub(crate) fn new(store: Result<Store, CacheError>, name: &str, ttl: Duration) -> Self {
        Self {
            store,
            name: format!("lock:{name}"),
            owner: Uuid::new_v4().to_string(),
            ttl,
        }
    }

    /// The id of the owner of this lock, so another lock of the same name knows it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// let lock = Cache::lock("docs:owner", 10.seconds());
    ///
    /// assert_eq!(lock.owner().len(), 36);
    /// ```
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// Hold the lock when no one holds it, without waiting. `true` when this lock holds it
    /// now.
    ///
    /// # Errors
    ///
    /// Fails when the store fails, as when Redis is down.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let first = Cache::lock("docs:acquire", 10.seconds());
    /// let second = Cache::lock("docs:acquire", 10.seconds());
    ///
    /// assert!(first.acquire().await?);
    /// assert!(!second.acquire().await?);
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub async fn acquire(&self) -> Result<bool, CacheError> {
        let store = self.store.clone()?;
        let acquired = store
            .put_new(&self.name, self.owner.clone(), Some(self.ttl))
            .await?;

        if acquired {
            tracing::debug!(store = %store.name(), lock = %self.name, "Lock acquired");
        }

        Ok(acquired)
    }

    /// Release the lock, only when this lock holds it: a lock that expired and was
    /// acquired by another owner stays with it. `true` when it was released.
    ///
    /// # Errors
    ///
    /// Fails when the store fails, as when Redis is down, or its driver does not release
    /// locks.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let lock = Cache::lock("docs:release", 10.seconds());
    ///
    /// lock.acquire().await?;
    ///
    /// assert!(lock.release().await?);
    /// assert!(!lock.release().await?);
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub async fn release(&self) -> Result<bool, CacheError> {
        let store = self.store.clone()?;
        let released = store.release(&self.name, &self.owner).await?;

        if released {
            tracing::debug!(store = %store.name(), lock = %self.name, "Lock released");
        }

        Ok(released)
    }

    /// Run the function holding the lock, and release it after, even when the function
    /// fails. `None` without running it when someone else holds the lock. When the lock
    /// cannot be released, as when Redis went down, it expires after its `ttl`.
    ///
    /// # Errors
    ///
    /// Fails with the error of the function, or when the store fails before it runs.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let sent = Cache::lock("docs:get", 10.seconds())
    ///     .get(|| async { Ok::<_, Exception>(3) })
    ///     .await?;
    ///
    /// assert_eq!(sent, Some(3));
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub async fn get<T, E, F, Fut>(&self, function: F) -> Result<Option<T>, Exception>
    where
        E: Into<Exception>,
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        if !self.acquire().await? {
            return Ok(None);
        }

        let result = function().await.map_err(Into::into);

        // The work is done: a lock that cannot be released expires after its `ttl`, and an
        // error here would make the caller run the work again.
        if let Err(error) = self.release().await {
            tracing::warn!(lock = %self.name, %error, "Lock not released");
        }

        result.map(Some)
    }

    /// Wait until the lock is free and hold it, for `wait` at most. Release it with
    /// [`Lock::release()`] when the work ends.
    ///
    /// # Errors
    ///
    /// Fails with [`CacheError::LockTimeout`], of status 423, when someone else held it
    /// all the time, or when the store fails.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let lock = Cache::lock("docs:block", 10.seconds());
    ///
    /// lock.block(5.seconds()).await?;
    /// // The work...
    /// lock.release().await?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// # })?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub async fn block(&self, wait: Duration) -> Result<(), CacheError> {
        let started = Instant::now();

        loop {
            if self.acquire().await? {
                return Ok(());
            }

            let waited = started.elapsed();

            if waited >= wait {
                return Err(CacheError::LockTimeout {
                    name: self.name.trim_start_matches("lock:").to_string(),
                });
            }

            tokio::time::sleep(RETRY.min(wait - waited)).await;
        }
    }
}
