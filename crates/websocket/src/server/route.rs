use std::fmt::{self, Debug, Formatter};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};
use std::time::Duration;

use athenna_http::__private::upgrade;
use athenna_http::{Context, IntoMiddleware, RateLimit, Route};

use super::handler::SocketHandler;
use super::handshake::WebSocketHandshake;
use super::serve;
use crate::WebSocket;

/// What a route changes of the section `websocket`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Settings {
    pub(crate) origins: Option<Vec<String>>,
    pub(crate) protocols: Vec<String>,
    pub(crate) max_message_size: Option<usize>,
    pub(crate) ping_interval: Option<Duration>,
    pub(crate) waiting: Option<usize>,
}

/// The settings of a route, which the functions after `route()` still change.
#[derive(Clone, Default)]
pub(crate) struct Shared(Arc<RwLock<Settings>>);

impl Shared {
    pub(crate) fn read(&self) -> RwLockReadGuard<'_, Settings> {
        self.0.read().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn change(&self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.0.write().unwrap_or_else(PoisonError::into_inner));
    }
}

impl WebSocket {
    /// Answer the WebSockets of a path, in the same port as the routes of HTTP. The groups,
    /// the middlewares, the session and the limits of the routes work in it too.
    ///
    /// A middleware that refuses the request answers before the connection opens, as a 401.
    /// The method runs after it opened, and the connection closes when the method returns:
    /// with the code 1000, or with 1011 after an error, which goes to the handler of errors
    /// and never to the client.
    ///
    /// The session is already saved when the method begins, so it reads the session and does
    /// not change it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// WebSocket::route("/orders/:id/live", async |ctx: Context, mut socket: Socket| {
    ///     let id: u64 = ctx.request.param("id")?;
    ///
    ///     socket.send(json!({ "order": id })).await?;
    ///
    ///     while let Some(message) = socket.receive().await? {
    ///         socket.send(message.text()?).await?;
    ///     }
    ///
    ///     Ok(())
    /// })
    /// .middleware("session");
    /// ```
    pub fn route<M: 'static, H: SocketHandler<M>>(path: &str, handler: H) -> SocketRoute {
        let settings = Shared::default();
        let handler = Arc::new(handler);
        let route = upgrade::route::<H, H::Schema, _>(path, {
            let settings = settings.clone();

            move |ctx: Context<H::Schema>| {
                let answer = serve::open(Arc::clone(&handler), &settings, ctx);

                async move { answer }
            }
        })
        .middleware(WebSocketHandshake(settings.clone()));

        SocketRoute { route, settings }
    }
}

/// A route of a WebSocket, created by [`WebSocket::route()`]. Its functions change it.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// WebSocket::route("/live", async |_: Context, _: Socket| Ok(()))
///     .middleware("session")
///     .name("live");
/// ```
#[derive(Clone)]
pub struct SocketRoute {
    route: Route,
    pub(crate) settings: Shared,
}

impl SocketRoute {
    /// Run a middleware before the connection opens, as in
    /// [`Route::middleware()`](athenna_http::Route::middleware). Its error refuses the
    /// connection.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # let route = WebSocket::route("/live", async |_: Context, _: Socket| Ok(()));
    /// route.middleware("session");
    /// ```
    pub fn middleware<K>(mut self, middleware: impl IntoMiddleware<K>) -> Self {
        self.route = self.route.middleware(middleware);
        self
    }

    /// Give the route a name, for `Route::url()` and `Route::temporary_signed_url()`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # let route = WebSocket::route("/live", async |_: Context, _: Socket| Ok(()));
    /// route.name("live");
    /// ```
    pub fn name(mut self, name: &str) -> Self {
        self.route = self.route.name(name);
        self
    }

    /// Limit how many connections a client opens in a time. It does not count the messages.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # let route = WebSocket::route("/live", async |_: Context, _: Socket| Ok(()));
    /// route.rate_limit(RateLimit::per_minute(10));
    /// ```
    pub fn rate_limit(mut self, limit: RateLimit) -> Self {
        self.route = self.route.rate_limit(limit);
        self
    }

    /// Let the pages of these sites connect, in place of `websocket.origins`. `*` is any
    /// text, as in `https://*.example.com`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # let route = WebSocket::route("/live", async |_: Context, _: Socket| Ok(()));
    /// route.origins(["https://app.example.com"]);
    /// ```
    pub fn origins<O: Into<String>>(self, origins: impl IntoIterator<Item = O>) -> Self {
        let origins = origins.into_iter().map(Into::into).collect();

        self.settings
            .change(|settings| settings.origins = Some(origins));
        self
    }

    /// The protocols that the route speaks, the preferred one first. The method reads the
    /// chosen one in `socket.protocol()`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # let route = WebSocket::route("/live", async |_: Context, _: Socket| Ok(()));
    /// route.protocols(["orders.v2", "orders.v1"]);
    /// ```
    pub fn protocols<P: Into<String>>(self, protocols: impl IntoIterator<Item = P>) -> Self {
        let protocols = protocols.into_iter().map(Into::into).collect();

        self.settings
            .change(|settings| settings.protocols = protocols);
        self
    }

    /// The biggest message of the client, in bytes, in place of
    /// `websocket.max_message_size`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # let route = WebSocket::route("/live", async |_: Context, _: Socket| Ok(()));
    /// route.max_message_size(1024 * 1024);
    /// ```
    pub fn max_message_size(self, bytes: usize) -> Self {
        self.settings
            .change(|settings| settings.max_message_size = Some(bytes));
        self
    }

    /// How often a quiet connection is checked, in place of `websocket.ping_interval`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # let route = WebSocket::route("/live", async |_: Context, _: Socket| Ok(()));
    /// route.ping_interval(Duration::from_secs(15));
    /// ```
    pub fn ping_interval(self, interval: Duration) -> Self {
        self.settings
            .change(|settings| settings.ping_interval = Some(interval));
        self
    }
}

impl Debug for SocketRoute {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SocketRoute")
            .field("settings", &*self.settings.read())
            .finish_non_exhaustive()
    }
}
