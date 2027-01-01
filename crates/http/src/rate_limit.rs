//! The limit of requests of each client, in `http.rate_limit`, and the ones of a route.

use std::fmt::{self, Debug, Formatter};
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use athenna_common::{Exception, Result};
use athenna_config::Config;
use moka::Expiry;
use moka::ops::compute::{CompResult, Op};
use moka::policy::EvictionPolicy;
use sha2::{Digest, Sha256};

use crate::config::{HttpConfig, HttpRateLimit};
use crate::context::Context;
use crate::exceptions::{ForbiddenException, TooManyRequestsException};
use crate::middleware::{ByName, ByValue, Middleware};
use crate::trust::Network;

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The longest that `exponential_backoff` blocks a client: a year.
const LONGEST: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// The closure of `.by()`.
trait KeyOf: Send + Sync {
    fn key(&self, ctx: Context) -> BoxFuture<'_, String>;
}

impl<F, Fut> KeyOf for F
where
    F: Fn(Context) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = String> + Send + 'static,
{
    fn key(&self, ctx: Context) -> BoxFuture<'_, String> {
        Box::pin(self(ctx))
    }
}

/// The closure of `.allow()`.
trait AllowOf: Send + Sync {
    fn allow(&self, ctx: Context) -> BoxFuture<'_, bool>;
}

impl<F, Fut> AllowOf for F
where
    F: Fn(Context) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = bool> + Send + 'static,
{
    fn allow(&self, ctx: Context) -> BoxFuture<'_, bool> {
        Box::pin(self(ctx))
    }
}

/// The closures of `.on_exceeding()`, `.on_exceeded()` and `.on_ban_reach()`.
trait CallbackOf: Send + Sync {
    fn call(&self, ctx: Context, key: String) -> BoxFuture<'_, ()>;
}

impl<F, Fut> CallbackOf for F
where
    F: Fn(Context, String) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    fn call(&self, ctx: Context, key: String) -> BoxFuture<'_, ()> {
        Box::pin(self(ctx, key))
    }
}

/// Who a limit counts.
#[derive(Clone)]
enum Key {
    Text(String),
    Code(Arc<dyn KeyOf>),
}

/// A text, as `"team:7"`, or an async closure of the request, that `.by()` takes.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// let by_team = RateLimit::per_minute(600).by("team:7");
/// let by_token = RateLimit::per_minute(60).by(async |ctx: Context| {
///     ctx.request.header("x-api-key").unwrap_or_default().to_string()
/// });
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot say who a rate limit counts",
    note = "give a text, as `\"team:7\"`, or a closure `async |ctx: Context| -> String`"
)]
pub trait IntoRateLimitKey<K> {
    #[doc(hidden)]
    #[allow(private_interfaces)]
    fn into_key(self) -> Key;
}

impl IntoRateLimitKey<ByName> for &str {
    #[allow(private_interfaces)]
    fn into_key(self) -> Key {
        Key::Text(self.to_string())
    }
}

impl IntoRateLimitKey<ByName> for String {
    #[allow(private_interfaces)]
    fn into_key(self) -> Key {
        Key::Text(self)
    }
}

impl<F, Fut> IntoRateLimitKey<ByValue> for F
where
    F: Fn(Context) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = String> + Send + 'static,
{
    #[allow(private_interfaces)]
    fn into_key(self) -> Key {
        Key::Code(Arc::new(self))
    }
}

/// A limit of requests: how many each client may make in a window of time. Past it, the
/// request is answered with a 429, and with a 403 after `ban` more.
///
/// Give it to `.rate_limit()` of a route, a group or a resource. It counts the request
/// before its body is read and before the middlewares, and a limit whose `.by()` or
/// `.allow()` is a closure counts as a middleware, in the order of `.middleware()`, as
/// the closure may read what a middleware found. Its routes leave the limit of
/// `http.rate_limit`, which runs before the global middlewares. What it does not change,
/// as `ban`, comes from [`Server::rate_limit()`](crate::Server::rate_limit) and
/// `http.rate_limit`.
///
/// The routes with the same limit share the counter of each client, and `.bucket()`
/// gives a limit a counter of its own.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// Route::post("/messages", async |ctx: Context| ctx.response.status(201).send(json!({})))
///     .rate_limit(RateLimit::per_minute(60));
///
/// // 10 a minute and 100 a day, counted for each team.
/// Route::post("/exports", async |ctx: Context| ctx.response.send(json!({})))
///     .rate_limit(
///         RateLimit::per_minute(10)
///             .and(RateLimit::per_day(100))
///             .bucket("exports")
///             .by(async |ctx: Context| ctx.request.header("x-team").unwrap_or_default().to_string()),
///     );
///
/// // Out of the limit of `http.rate_limit`.
/// Route::get("/health", async |ctx: Context| ctx.response.send("ok")).rate_limit(RateLimit::none());
/// ```
#[derive(Clone)]
pub struct RateLimit {
    /// The windows: how many requests in how long.
    windows: Vec<(u64, Duration)>,
    pub(crate) none: bool,
    bucket: Option<String>,
    key: Option<Key>,
    global: bool,
    ban: Option<u64>,
    allow: Option<Arc<dyn AllowOf>>,
    continue_exceeding: Option<bool>,
    exponential_backoff: Option<bool>,
    skip_on_error: Option<bool>,
    store: Option<String>,
    on_exceeding: Option<Arc<dyn CallbackOf>>,
    on_exceeded: Option<Arc<dyn CallbackOf>>,
    on_ban_reach: Option<Arc<dyn CallbackOf>>,
}

impl Debug for RateLimit {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RateLimit")
            .field("windows", &self.windows)
            .field("none", &self.none)
            .field("bucket", &self.bucket)
            .field("global", &self.global)
            .field("ban", &self.ban)
            .field("store", &self.store)
            .finish_non_exhaustive()
    }
}

impl RateLimit {
    fn empty() -> Self {
        Self {
            windows: Vec::new(),
            none: false,
            bucket: None,
            key: None,
            global: false,
            ban: None,
            allow: None,
            continue_exceeding: None,
            exponential_backoff: None,
            skip_on_error: None,
            store: None,
            on_exceeding: None,
            on_exceeded: None,
            on_ban_reach: None,
        }
    }

    /// `max` requests in each window of `span`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per(100, 5.minutes());
    /// ```
    pub fn per(max: u64, span: Duration) -> Self {
        Self {
            windows: vec![(max, span)],
            ..Self::empty()
        }
    }

    /// `max` requests a second.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_second(10);
    /// ```
    pub fn per_second(max: u64) -> Self {
        Self::per(max, Duration::from_secs(1))
    }

    /// `max` requests a minute.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(60);
    /// ```
    pub fn per_minute(max: u64) -> Self {
        Self::per(max, Duration::from_secs(60))
    }

    /// `max` requests an hour.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_hour(1_000);
    /// ```
    pub fn per_hour(max: u64) -> Self {
        Self::per(max, Duration::from_secs(60 * 60))
    }

    /// `max` requests a day.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_day(10_000);
    /// ```
    pub fn per_day(max: u64) -> Self {
        Self::per(max, Duration::from_secs(24 * 60 * 60))
    }

    /// No limit: the route leaves the limit of `http.rate_limit`, and the ones of its
    /// groups.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/health", async |ctx: Context| ctx.response.send("ok")).rate_limit(RateLimit::none());
    /// ```
    pub fn none() -> Self {
        Self {
            none: true,
            ..Self::empty()
        }
    }

    /// Another window, that the request must also respect, as 100 a day over 10 a
    /// minute. Only the windows of `other` are used.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(10).and(RateLimit::per_day(100));
    /// ```
    #[must_use]
    pub fn and(mut self, other: RateLimit) -> Self {
        self.windows.extend(other.windows);
        self
    }

    /// Count who makes the request by this text or closure, instead of the address of the
    /// client, as the id of a user or of a team. With a closure, the limit of a route
    /// counts as a middleware, after its body is read and after the middlewares given
    /// before it, so the closure may read them.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(60).by(async |ctx: Context| {
    ///     ctx.request.header("x-api-key").unwrap_or_default().to_string()
    /// });
    /// ```
    #[must_use]
    pub fn by<K>(mut self, key: impl IntoRateLimitKey<K>) -> Self {
        self.key = Some(key.into_key());
        self
    }

    /// Give the limit a counter of its own, apart from the other limits with the same
    /// windows.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(60).bucket("uploads");
    /// ```
    #[must_use]
    pub fn bucket(mut self, name: impl Into<String>) -> Self {
        self.bucket = Some(name.into());
        self
    }

    /// One counter for every client together, as 1000 sign ups a minute in the whole
    /// application. Give it a `bucket` too, so it does not share the counter with other
    /// limits.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(1_000).bucket("signups").global();
    /// ```
    #[must_use]
    pub fn global(mut self) -> Self {
        self.global = true;
        self
    }

    /// Answer with a 403, instead of a 429, after `requests` more past the limit.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(60).ban(100);
    /// ```
    #[must_use]
    pub fn ban(mut self, requests: u64) -> Self {
        self.ban = Some(requests);
        self
    }

    /// Leave out of the limit the requests that the closure allows, as the ones of a
    /// monitor. The limit of a route then counts as a middleware, as with a closure of
    /// `.by()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(60).allow(async |ctx: Context| {
    ///     ctx.request.header("user-agent").is_some_and(|agent| agent.starts_with("Monitor/"))
    /// });
    /// ```
    #[must_use]
    pub fn allow<F, Fut>(mut self, allow: F) -> Self
    where
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        self.allow = Some(Arc::new(allow));
        self
    }

    /// Start the window again with each request past the limit, so a client that keeps
    /// trying stays blocked.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(5).continue_exceeding();
    /// ```
    #[must_use]
    pub fn continue_exceeding(mut self) -> Self {
        self.continue_exceeding = Some(true);
        self
    }

    /// Double the time that a client is blocked with each request past the limit.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(5).exponential_backoff();
    /// ```
    #[must_use]
    pub fn exponential_backoff(mut self) -> Self {
        self.exponential_backoff = Some(true);
        self
    }

    /// Let the request pass when the store of the counters fails, instead of failing it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(60).store("redis").skip_on_error();
    /// ```
    #[must_use]
    pub fn skip_on_error(mut self) -> Self {
        self.skip_on_error = Some(true);
        self
    }

    /// Keep the counters in a store of the cache, as `redis`, so every server shares
    /// them. It needs the feature `cache`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(60).store("redis");
    /// ```
    #[must_use]
    pub fn store(mut self, name: impl Into<String>) -> Self {
        self.store = Some(name.into());
        self
    }

    /// Run a closure in each request that the limit lets pass, with who it counts: once
    /// for each window, with `.and()`, that still has room.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(60).on_exceeding(async |ctx: Context, key: String| {
    ///     athenna_logger::Log::debug(format!("{key} called {}", ctx.request.base_url()));
    /// });
    /// ```
    #[must_use]
    pub fn on_exceeding<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(Context, String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.on_exceeding = Some(Arc::new(callback));
        self
    }

    /// Run a closure in each request past the limit, with who it counts.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(60).on_exceeded(async |_: Context, key: String| {
    ///     athenna_logger::Log::warn(format!("{key} passed the limit"));
    /// });
    /// ```
    #[must_use]
    pub fn on_exceeded<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(Context, String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.on_exceeded = Some(Arc::new(callback));
        self
    }

    /// Run a closure in each request that `ban` answers with a 403, with who it counts.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let limit = RateLimit::per_minute(60).ban(100).on_ban_reach(async |_: Context, key: String| {
    ///     athenna_logger::Log::warn(format!("{key} was banned"));
    /// });
    /// ```
    #[must_use]
    pub fn on_ban_reach<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(Context, String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.on_ban_reach = Some(Arc::new(callback));
        self
    }

    /// This limit, with what it does not change taken from another one.
    fn over(&self, base: &RateLimit) -> RateLimit {
        RateLimit {
            windows: if self.windows.is_empty() {
                base.windows.clone()
            } else {
                self.windows.clone()
            },
            none: self.none,
            bucket: self.bucket.clone().or_else(|| base.bucket.clone()),
            key: self.key.clone().or_else(|| base.key.clone()),
            global: self.global || base.global,
            ban: self.ban.or(base.ban),
            allow: self.allow.clone().or_else(|| base.allow.clone()),
            continue_exceeding: self.continue_exceeding.or(base.continue_exceeding),
            exponential_backoff: self.exponential_backoff.or(base.exponential_backoff),
            skip_on_error: self.skip_on_error.or(base.skip_on_error),
            store: self.store.clone().or_else(|| base.store.clone()),
            on_exceeding: self
                .on_exceeding
                .clone()
                .or_else(|| base.on_exceeding.clone()),
            on_exceeded: self
                .on_exceeded
                .clone()
                .or_else(|| base.on_exceeded.clone()),
            on_ban_reach: self
                .on_ban_reach
                .clone()
                .or_else(|| base.on_ban_reach.clone()),
        }
    }

    /// Count the request, and fail it past the limit.
    async fn check(&self, ctx: &Context, config: &HttpRateLimit) -> Result<()> {
        let client = ctx.request.address();
        let key = match &self.key {
            Some(Key::Text(text)) => text.clone(),
            Some(Key::Code(code)) => code.key(ctx.clone()).await,
            None => client_key(client),
        };

        if allowed(&config.allow_list, client, &key) {
            return Ok(());
        }

        if let Some(allow) = &self.allow
            && allow.allow(ctx.clone()).await
        {
            return Ok(());
        }

        let windows = if self.windows.is_empty() {
            vec![(config.max, config.time_window)]
        } else {
            self.windows.clone()
        };
        let counts = Counts {
            continue_exceeding: self.continue_exceeding.unwrap_or(config.continue_exceeding),
            exponential_backoff: self
                .exponential_backoff
                .unwrap_or(config.exponential_backoff),
        };
        let store = self.store.clone().or_else(|| config.store.clone());
        let ban = self.ban.or(config.ban);
        let labels = Labels::of(config);

        for (max, window) in windows {
            let counter = counter_key(
                self.bucket.as_deref(),
                max,
                window,
                (!self.global).then_some(key.as_str()),
            );
            let (current, ttl) = match count(store.as_deref(), &counter, max, window, counts).await
            {
                Ok(counted) => counted,
                Err(Failure::Store(_)) if self.skip_on_error.unwrap_or(config.skip_on_error) => {
                    continue;
                }
                Err(Failure::Store(error) | Failure::Config(error)) => return Err(error),
            };
            let reset = ttl.as_millis().div_ceil(1000);

            if current <= max {
                labels.passed(ctx, config, max, max - current, reset);

                if let Some(callback) = &self.on_exceeding {
                    callback.call(ctx.clone(), key.clone()).await;
                }

                continue;
            }

            if let Some(callback) = &self.on_exceeded {
                callback.call(ctx.clone(), key.clone()).await;
            }

            labels.exceeded(ctx, config, max, reset);

            let message = format!("Rate limit exceeded, retry in {}", after(reset));

            if ban.is_some_and(|ban| current - max > ban) {
                if let Some(callback) = &self.on_ban_reach {
                    callback.call(ctx.clone(), key.clone()).await;
                }

                return Err(ForbiddenException::new(message));
            }

            return Err(TooManyRequestsException::new(message));
        }

        Ok(())
    }
}

impl Middleware for RateLimit {
    async fn handle(&self, ctx: Context) -> Result<()> {
        let config = Config::get::<HttpConfig>();

        if !config.rate_limit.enabled || self.none {
            return Ok(());
        }

        // The limit of the route counted the request before its body was read.
        if ctx.request.counted(self) {
            return Ok(());
        }

        self.over(&server_limit())
            .check(&ctx, &config.rate_limit)
            .await
    }
}

impl RateLimit {
    /// Tell if the limit counts the request before its body is read: no closure says who
    /// it counts or who passes, as one could read the body, or the user that a middleware
    /// found.
    fn early(&self) -> bool {
        !matches!(self.key, Some(Key::Code(_))) && self.allow.is_none()
    }
}

/// Count a request with the limits of its route that need no closure, before its body
/// is read, so a client past them sends no form to the disk. The others count as
/// middlewares.
pub(crate) async fn early(ctx: &Context, limits: &[Arc<RateLimit>]) -> Result<Vec<Arc<RateLimit>>> {
    let config = Config::get::<HttpConfig>();
    let mut counted = Vec::new();

    if !config.rate_limit.enabled {
        return Ok(counted);
    }

    let server = server_limit();

    for own in limits.iter().filter(|limit| !limit.none) {
        let limit = own.over(&server);

        if limit.early() {
            limit.check(ctx, &config.rate_limit).await?;
            counted.push(Arc::clone(own));
        }
    }

    Ok(counted)
}

/// The options of `Server::rate_limit()`.
static SERVER: Mutex<Option<RateLimit>> = Mutex::new(None);

fn server() -> MutexGuard<'static, Option<RateLimit>> {
    SERVER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Change the limit of `http.rate_limit`, with what a configuration cannot have.
pub(crate) fn set_server_limit(limit: RateLimit) {
    *server() = Some(limit);
}

fn server_limit() -> RateLimit {
    server().clone().unwrap_or_else(RateLimit::empty)
}

/// Whether `http.rate_limit` counts every request.
pub(crate) fn is_global() -> bool {
    let config = Config::get::<HttpConfig>();

    config.rate_limit.enabled && config.rate_limit.global
}

/// Count a request of a route without a limit of its own, with the limit of
/// `http.rate_limit`, before its body is read.
pub(crate) async fn global(ctx: &Context) -> Result<()> {
    let config = Config::get::<HttpConfig>();

    let limit = server_limit();

    if limit.none {
        return Ok(());
    }

    limit.check(ctx, &config.rate_limit).await
}

/// The client of a request: its address, or its network `/64` for IPv6, as a provider
/// gives a whole network to one client.
fn client_key(client: IpAddr) -> String {
    match client.to_canonical() {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => {
            let network = u128::from(address) & (u128::MAX << 64);

            format!("{}/64", std::net::Ipv6Addr::from(network))
        }
    }
}

/// Tell if `http.rate_limit.allow_list` has the client: an address or a network has its
/// address, and any other entry is who `.by()` says. A client never passes for an address
/// by its `.by()`.
fn allowed(list: &[String], client: IpAddr, key: &str) -> bool {
    list.iter().any(|entry| match Network::parse(entry) {
        Some(network) => network.contains(client),
        None => entry == key,
    })
}

/// The key of a counter: a hash of the bucket, the window and who it counts, so no text
/// of a client reaches another counter.
fn counter_key(bucket: Option<&str>, max: u64, window: Duration, who: Option<&str>) -> String {
    let mut hash = Sha256::new();

    for part in [
        bucket.unwrap_or_default(),
        &max.to_string(),
        &window.as_millis().to_string(),
        who.unwrap_or("\0global"),
    ] {
        hash.update(part.len().to_le_bytes());
        hash.update(part.as_bytes());
    }

    let digest = hash.finalize();
    let hex: String = digest
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect();

    format!("rate_limit:{hex}")
}

/// How the counter changes past the limit.
#[derive(Debug, Clone, Copy)]
struct Counts {
    continue_exceeding: bool,
    exponential_backoff: bool,
}

impl Counts {
    /// How long the window lasts from now, after the request number `current`. `None`
    /// keeps the end of the window.
    fn renew(self, current: u64, max: u64, window: Duration) -> Option<Duration> {
        if current <= max {
            return None;
        }

        if self.continue_exceeding {
            return Some(window);
        }

        if self.exponential_backoff {
            let exponent = u32::try_from(current - max - 1).unwrap_or(u32::MAX);

            return Some(
                2u32.checked_pow(exponent)
                    .and_then(|times| window.checked_mul(times))
                    .map_or(LONGEST, |span| span.min(LONGEST)),
            );
        }

        None
    }
}

/// Why a counter could not count.
enum Failure {
    /// The store failed, as Redis down.
    #[cfg_attr(not(feature = "cache"), allow(dead_code))]
    Store(Exception),
    /// The configuration is wrong, as a store that does not exist.
    Config(Exception),
}

/// Count a request: how many the window has, with this one, and how long until it ends.
async fn count(
    store: Option<&str>,
    key: &str,
    max: u64,
    window: Duration,
    counts: Counts,
) -> std::result::Result<(u64, Duration), Failure> {
    match store {
        None => Ok(memory(key, max, window, counts)),
        #[cfg(feature = "cache")]
        Some(store) => stored::count(store, key, max, window, counts).await,
        #[cfg(not(feature = "cache"))]
        Some(store) => Err(Failure::Config(Exception::new(format!(
            "The rate limit keeps its counters in the store `{store}`, which needs the feature `cache` of athenna-http."
        )))),
    }
}

/// A counter in the memory of the process.
#[derive(Debug, Clone, Copy)]
struct Entry {
    count: u64,
    until: Instant,
}

/// Removes a counter when its window ends.
struct Ends;

impl Expiry<String, Entry> for Ends {
    fn expire_after_create(&self, _: &String, entry: &Entry, now: Instant) -> Option<Duration> {
        Some(entry.until.saturating_duration_since(now))
    }

    fn expire_after_update(
        &self,
        _: &String,
        entry: &Entry,
        now: Instant,
        _: Option<Duration>,
    ) -> Option<Duration> {
        Some(entry.until.saturating_duration_since(now))
    }
}

/// The counters in memory, with the size they were made with.
static MEMORY: Mutex<Option<(u64, moka::sync::Cache<String, Entry>)>> = Mutex::new(None);

fn counters(size: u64) -> moka::sync::Cache<String, Entry> {
    let mut memory = MEMORY.lock().unwrap_or_else(PoisonError::into_inner);

    if let Some((made, cache)) = &*memory
        && *made == size
    {
        return cache.clone();
    }

    let cache = moka::sync::Cache::builder()
        .max_capacity(size)
        .eviction_policy(EvictionPolicy::lru())
        .expire_after(Ends)
        .build();

    *memory = Some((size, cache.clone()));
    cache
}

/// Count a request in memory, at once for each key, so parallel requests never lose a
/// count.
fn memory(key: &str, max: u64, window: Duration, counts: Counts) -> (u64, Duration) {
    let size = u64::try_from(Config::get::<HttpConfig>().rate_limit.cache).unwrap_or(u64::MAX);
    let now = Instant::now();
    let later = |span: Duration| now.checked_add(span).unwrap_or(now);
    let changed = counters(size)
        .entry(key.to_string())
        .and_compute_with(|current| {
            let entry = match current.map(|entry| entry.into_value()) {
                Some(entry) if entry.until > now => {
                    let count = entry.count.saturating_add(1);
                    let until = counts.renew(count, max, window).map_or(entry.until, &later);

                    Entry { count, until }
                }
                _ => Entry {
                    count: 1,
                    until: later(window),
                },
            };

            Op::Put(entry)
        });
    let entry = match changed {
        CompResult::Inserted(entry) | CompResult::ReplacedWith(entry) => entry.into_value(),
        CompResult::Unchanged(entry) | CompResult::Removed(entry) => entry.into_value(),
        CompResult::StillNone(_) => Entry {
            count: 1,
            until: later(window),
        },
    };

    (entry.count, entry.until.saturating_duration_since(now))
}

/// The counters in a store of the cache.
#[cfg(feature = "cache")]
mod stored {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use athenna_cache::Cache;
    use athenna_common::Exception;
    use serde::{Deserialize, Serialize};

    use super::{Counts, Failure};

    /// How long a request waits for the lock of its counter, in a store without scripts.
    const LOCK_WAIT: Duration = Duration::from_secs(2);

    /// How long the lock lives when its owner stops before releasing it.
    const LOCK_TTL: Duration = Duration::from_secs(10);

    /// Counts a request in Redis at once, as the requests of every server.
    #[cfg(feature = "redis")]
    const SCRIPT: &str = r#"
local current = redis.call('INCR', KEYS[1])
local window = tonumber(ARGV[1])
local max = tonumber(ARGV[2])
local longest = tonumber(ARGV[5])
local ttl = window

if current == 1 or (ARGV[3] == '1' and current > max) then
  redis.call('PEXPIRE', KEYS[1], window)
elseif ARGV[4] == '1' and current > max then
  ttl = math.floor(math.min(window * (2 ^ (current - max - 1)), longest))
  redis.call('PEXPIRE', KEYS[1], ttl)
else
  ttl = redis.call('PTTL', KEYS[1])

  if ttl < 0 then
    ttl = window
    redis.call('PEXPIRE', KEYS[1], window)
  end
end

return {current, ttl}
"#;

    /// A counter in a store without scripts.
    #[derive(Debug, Serialize, Deserialize)]
    struct Stored {
        count: u64,
        /// When the window ends, in milliseconds since 1970.
        until: u64,
    }

    fn store_error(error: impl std::fmt::Display) -> Failure {
        Failure::Store(Exception::new(format!(
            "The rate limit could not count the request: {error}"
        )))
    }

    fn millis(time: SystemTime) -> u64 {
        time.duration_since(UNIX_EPOCH).map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
    }

    pub(super) async fn count(
        name: &str,
        key: &str,
        max: u64,
        window: Duration,
        counts: Counts,
    ) -> Result<(u64, Duration), Failure> {
        let store = Cache::store(name).map_err(|error| {
            Failure::Config(Exception::new(format!(
                "The rate limit keeps its counters in the store `{name}`: {error}"
            )))
        })?;

        // A store that is off keeps nothing, so no request would be limited.
        if store.config().enabled == Some(false) {
            return Err(Failure::Config(Exception::new(format!(
                "The rate limit keeps its counters in the store `{name}`, which is off."
            ))));
        }

        #[cfg(feature = "redis")]
        if let Some(driver) = store.driver::<athenna_cache::RedisDriver>() {
            let mut connection = driver.client().await.map_err(store_error)?;
            let window_ms = u64::try_from(window.as_millis()).unwrap_or(u64::MAX);
            let longest = u64::try_from(super::LONGEST.as_millis()).unwrap_or(u64::MAX);
            let (current, ttl): (u64, i64) = athenna_cache::redis::Script::new(SCRIPT)
                .key(driver.key(key))
                .arg(window_ms)
                .arg(max)
                .arg(u8::from(counts.continue_exceeding))
                .arg(u8::from(counts.exponential_backoff))
                .arg(longest)
                .invoke_async(&mut connection)
                .await
                .map_err(store_error)?;

            return Ok((
                current,
                Duration::from_millis(u64::try_from(ttl).unwrap_or_default()),
            ));
        }

        // Another task changes the counter, so a request that stops in the middle, as by
        // its timeout, still releases the lock.
        let key = key.to_string();
        let task = tokio::spawn(async move {
            let lock = store.lock(&key, LOCK_TTL);

            lock.block(LOCK_WAIT).await.map_err(store_error)?;

            let counted = async {
                let now = SystemTime::now();
                let now_ms = millis(now);
                let later = |span: Duration| {
                    now_ms.saturating_add(u64::try_from(span.as_millis()).unwrap_or(u64::MAX))
                };
                let stored = store
                    .get::<Stored>(&key)
                    .await
                    .map_err(store_error)?
                    .filter(|stored| stored.until > now_ms);
                let next = match stored {
                    Some(stored) => {
                        let count = stored.count.saturating_add(1);
                        let until = counts.renew(count, max, window).map_or(stored.until, later);

                        Stored { count, until }
                    }
                    None => Stored {
                        count: 1,
                        until: later(window),
                    },
                };
                let ttl = Duration::from_millis(next.until.saturating_sub(now_ms));

                store.set(&key, &next).ttl(ttl).await.map_err(store_error)?;

                Ok((next.count, ttl))
            }
            .await;

            // The lock expires anyway, and the counter is already written.
            let _ = lock.release().await;

            counted
        });

        task.await.map_err(store_error)?
    }
}

/// The names of the headers, of the draft of the IETF or the usual ones.
struct Labels {
    limit: &'static str,
    remaining: &'static str,
    reset: &'static str,
}

impl Labels {
    fn of(config: &HttpRateLimit) -> Self {
        if config.enable_draft_spec {
            Self {
                limit: "ratelimit-limit",
                remaining: "ratelimit-remaining",
                reset: "ratelimit-reset",
            }
        } else {
            Self {
                limit: "x-ratelimit-limit",
                remaining: "x-ratelimit-remaining",
                reset: "x-ratelimit-reset",
            }
        }
    }

    /// The headers of a request that passed. With more than one limit, the answer shows
    /// the one with the fewest requests left.
    fn passed(&self, ctx: &Context, config: &HttpRateLimit, max: u64, left: u64, reset: u128) {
        let headers = &config.add_headers_on_exceeding;
        let fewer = ctx
            .response
            .header_value(self.remaining)
            .and_then(|value| value.parse::<u64>().ok())
            .is_none_or(|shown| left < shown);

        if !fewer {
            return;
        }

        if headers.limit {
            ctx.response.header(self.limit, max);
        }

        if headers.remaining {
            ctx.response.header(self.remaining, left);
        }

        if headers.reset {
            ctx.response.header(self.reset, reset);
        }
    }

    /// The headers of a request past the limit.
    fn exceeded(&self, ctx: &Context, config: &HttpRateLimit, max: u64, reset: u128) {
        let headers = &config.add_headers;

        if headers.limit {
            ctx.response.header(self.limit, max);
        }

        if headers.remaining {
            ctx.response.header(self.remaining, 0);
        }

        if headers.reset {
            ctx.response.header(self.reset, reset);
        }

        if headers.retry_after {
            ctx.response.header("retry-after", reset);
        }
    }
}

/// How long until a retry, as `1 minute` or `30 seconds`, rounded to the closest unit.
fn after(seconds: u128) -> String {
    let milliseconds = seconds.saturating_mul(1000);
    let (size, unit) = match milliseconds {
        0..1_000 => (1, "millisecond"),
        1_000..60_000 => (1_000, "second"),
        60_000..3_600_000 => (60_000, "minute"),
        3_600_000..86_400_000 => (3_600_000, "hour"),
        86_400_000..31_557_600_000 => (86_400_000, "day"),
        _ => (31_557_600_000, "year"),
    };
    let amount = milliseconds.saturating_add(size / 2) / size;

    if amount == 1 {
        format!("{amount} {unit}")
    } else {
        format!("{amount} {unit}s")
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::{after, client_key};

    #[test]
    fn a_network_of_ipv6_is_one_client_and_an_ipv4_in_ipv6_is_itself() {
        let parse = |text: &str| text.parse::<IpAddr>().unwrap();

        assert_eq!(
            client_key(parse("2001:db8:1:2:aaaa::1")),
            "2001:db8:1:2::/64"
        );
        assert_eq!(
            client_key(parse("2001:db8:1:2:bbbb::9")),
            client_key(parse("2001:db8:1:2:aaaa::1"))
        );
        assert_eq!(client_key(parse("::ffff:203.0.113.7")), "203.0.113.7");
        assert_ne!(
            client_key(parse("::ffff:203.0.113.7")),
            client_key(parse("::ffff:203.0.113.8"))
        );
    }

    #[test]
    fn the_wait_is_written_as_people_say_it() {
        assert_eq!(after(60), "1 minute");
        assert_eq!(after(1), "1 second");
        assert_eq!(after(30), "30 seconds");
        assert_eq!(after(90), "2 minutes");
        assert_eq!(after(0), "0 milliseconds");
    }
}
