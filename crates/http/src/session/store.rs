//! Where the sessions are kept: the trait of a store, and the stores of a project.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, PoisonError, RwLock};
use std::time::Duration;

use athenna_common::Result;

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Who made the last request of a session, for a store that keeps it, as a table of
/// the devices of a user.
///
/// # Examples
///
/// ```
/// use athenna_http::Identity;
///
/// fn device(identity: &Identity) -> String {
///     format!("{} ({})", identity.ip(), identity.user_agent().unwrap_or("unknown"))
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Identity {
    pub(crate) ip: String,
    pub(crate) user_agent: Option<String>,
}

impl Identity {
    /// The address of the client, after the trusted proxies.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::Identity;
    ///
    /// fn ip(identity: &Identity) -> &str {
    ///     identity.ip()
    /// }
    /// ```
    pub fn ip(&self) -> &str {
        &self.ip
    }

    /// The header `User-Agent` of the request, as long as 500 characters.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::Identity;
    ///
    /// fn browser(identity: &Identity) -> &str {
    ///     identity.user_agent().unwrap_or("unknown")
    /// }
    /// ```
    pub fn user_agent(&self) -> Option<&str> {
        self.user_agent.as_deref()
    }
}

/// How a store writes a session.
///
/// # Examples
///
/// ```
/// use athenna_http::Write;
///
/// fn only_update(write: Write) -> bool {
///     write == Write::Existing
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Write {
    /// A session that the store did not have: create it.
    New,
    /// A session that the store had when the request began: update it only when it still
    /// exists, so one destroyed in the meantime, as by a logout, stays destroyed.
    Existing,
}

/// Where the sessions are kept, for a store that Athenna does not have, as Memcached.
/// [`Server::session_store()`](crate::Server::session_store) gives it a name, which
/// `http.session.driver` chooses.
///
/// Athenna turns the session into a text, and encrypts it with `http.session.encrypt`, so
/// a store keeps each text as it came, under the id of its session.
///
/// # Examples
///
/// ```rust standalone_crate
/// use std::collections::HashMap;
/// use std::sync::Mutex;
/// use std::time::Duration;
///
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_http::{Identity, SessionStore, Write};
///
/// /// Keeps the sessions in a map, without an end.
/// #[derive(Default)]
/// struct MapStore {
///     sessions: Mutex<HashMap<String, String>>,
/// }
///
/// impl SessionStore for MapStore {
///     async fn read(&self, id: &str, _: Duration) -> Result<Option<String>> {
///         Ok(self.sessions.lock().unwrap_or_else(|error| error.into_inner()).get(id).cloned())
///     }
///
///     async fn write(
///         &self,
///         id: &str,
///         payload: String,
///         _: Duration,
///         _: &Identity,
///         write: Write,
///     ) -> Result<()> {
///         let mut sessions = self.sessions.lock().unwrap_or_else(|error| error.into_inner());
///
///         if write == Write::New || sessions.contains_key(id) {
///             sessions.insert(id.to_string(), payload);
///         }
///
///         Ok(())
///     }
///
///     async fn destroy(&self, id: &str) -> Result<()> {
///         self.sessions.lock().unwrap_or_else(|error| error.into_inner()).remove(id);
///
///         Ok(())
///     }
/// }
///
/// Server::session_store("map", MapStore::default());
/// ```
pub trait SessionStore: Send + Sync + 'static {
    /// The text kept under the id. `None` when there is no session with it, or when it
    /// was idle for longer than `lifetime`.
    ///
    /// # Errors
    ///
    /// When the store cannot be reached. The request answers 500.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// use athenna_common::prelude::*;
    /// use athenna_http::SessionStore;
    ///
    /// async fn exists(store: &impl SessionStore, id: &str) -> Result<bool> {
    ///     Ok(store.read(id, Duration::from_secs(7200)).await?.is_some())
    /// }
    /// ```
    fn read(
        &self,
        id: &str,
        lifetime: Duration,
    ) -> impl Future<Output = Result<Option<String>>> + Send;

    /// Keep the text under the id, to expire when idle for longer than `lifetime`. With
    /// [`Write::Existing`], only a session that still exists is updated.
    ///
    /// # Errors
    ///
    /// When the store cannot be reached. The request answers 500.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// use athenna_common::prelude::*;
    /// use athenna_http::{Identity, SessionStore, Write};
    ///
    /// async fn copy(store: &impl SessionStore, id: &str, identity: &Identity) -> Result<()> {
    ///     let lifetime = Duration::from_secs(7200);
    ///
    ///     if let Some(payload) = store.read(id, lifetime).await? {
    ///         store.write("copy", payload, lifetime, identity, Write::New).await?;
    ///     }
    ///
    ///     Ok(())
    /// }
    /// ```
    fn write(
        &self,
        id: &str,
        payload: String,
        lifetime: Duration,
        identity: &Identity,
        write: Write,
    ) -> impl Future<Output = Result<()>> + Send;

    /// Delete the session of the id, as one whose id changed.
    ///
    /// # Errors
    ///
    /// When the store cannot be reached. The request answers 500.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::SessionStore;
    ///
    /// async fn logout(store: &impl SessionStore, id: &str) -> Result<()> {
    ///     store.destroy(id).await
    /// }
    /// ```
    fn destroy(&self, id: &str) -> impl Future<Output = Result<()>> + Send;

    /// Delete the sessions idle for longer than `lifetime`, for a store whose keys do not
    /// expire alone. It runs in a task of its own, on some requests, as the lottery of
    /// `http.session.lottery` says. By default, nothing.
    ///
    /// # Errors
    ///
    /// When the store cannot be reached. The log of errors has it.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// use athenna_common::prelude::*;
    /// use athenna_http::SessionStore;
    ///
    /// async fn clean(store: &impl SessionStore) -> Result<()> {
    ///     store.collect_garbage(Duration::from_secs(7200)).await
    /// }
    /// ```
    fn collect_garbage(&self, lifetime: Duration) -> impl Future<Output = Result<()>> + Send {
        let _ = lifetime;

        async { Ok(()) }
    }
}

/// A store, whatever its type.
pub(crate) trait AnyStore: Send + Sync {
    fn read<'a>(&'a self, id: &'a str, lifetime: Duration)
    -> BoxFuture<'a, Result<Option<String>>>;

    fn write<'a>(
        &'a self,
        id: &'a str,
        payload: String,
        lifetime: Duration,
        identity: &'a Identity,
        write: Write,
    ) -> BoxFuture<'a, Result<()>>;

    fn destroy<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>>;

    fn collect_garbage(&self, lifetime: Duration) -> BoxFuture<'_, Result<()>>;
}

impl<S: SessionStore> AnyStore for S {
    fn read<'a>(
        &'a self,
        id: &'a str,
        lifetime: Duration,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(SessionStore::read(self, id, lifetime))
    }

    fn write<'a>(
        &'a self,
        id: &'a str,
        payload: String,
        lifetime: Duration,
        identity: &'a Identity,
        write: Write,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(SessionStore::write(
            self, id, payload, lifetime, identity, write,
        ))
    }

    fn destroy<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(SessionStore::destroy(self, id))
    }

    fn collect_garbage(&self, lifetime: Duration) -> BoxFuture<'_, Result<()>> {
        Box::pin(SessionStore::collect_garbage(self, lifetime))
    }
}

/// The stores of the project, by name.
static STORES: LazyLock<RwLock<HashMap<String, Arc<dyn AnyStore>>>> =
    LazyLock::new(RwLock::default);

/// Give a store of the project a name.
pub(crate) fn extend(name: &str, store: impl SessionStore) {
    STORES
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(name.to_string(), Arc::new(store));
}

/// The store of the project with the name.
pub(crate) fn of_project(name: &str) -> Option<Arc<dyn AnyStore>> {
    STORES
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(name)
        .cloned()
}
