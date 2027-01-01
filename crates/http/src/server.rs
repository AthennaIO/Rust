//! The HTTP server.

use std::convert::Infallible;
use std::fmt::{self, Debug, Formatter};
use std::future::{Future, IntoFuture};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use athenna_common::{Exception, Result, Value};
use athenna_config::Config;
use futures_util::FutureExt;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioTimer};
use hyper_util::server::conn::auto;
use hyper_util::server::graceful::GracefulShutdown;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};

use crate::config::HttpConfig;
use crate::dispatch::{AFTER, Connection, dispatch};
use crate::middleware::{
    Interceptor, Middleware, Terminator, add_interceptor, add_middleware, add_terminator,
};
use crate::openapi;
use crate::rate_limit::RateLimit;
use crate::router::{self, Route};
use crate::wire::{HeaderTimer, Wire};

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

struct Running {
    address: SocketAddr,
    host: String,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

fn running() -> MutexGuard<'static, Option<Running>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The HTTP server of the application: it answers the routes of [`Route`].
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// # #[tokio::main]
/// # async fn main() -> Result<()> {
/// Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
///
/// let address = Server::listen().await?; // `HOST` and `PORT`
///
/// println!("Listening on http://{address}");
///
/// Server::close().await;
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Server;

impl Server {
    /// Start to answer requests, on `http.host` and `http.port` unless `.host()` and
    /// `.port()` choose others. `.await` gives the address, once the server listens.
    ///
    /// The requests run on the runtime of tokio that calls it, until
    /// [`close()`](Self::close).
    ///
    /// # Errors
    ///
    /// When the routes have a mistake, when the server already listens, or when the
    /// address cannot be used, as a port of another program.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<()> {
    /// let address = Server::listen().host("127.0.0.1").port(0).await?; // 0 takes a free port
    ///
    /// assert!(Server::is_listening());
    /// assert_eq!(Server::get_port(), Some(address.port()));
    ///
    /// Server::close().await;
    /// # Ok(())
    /// # }
    /// ```
    pub fn listen() -> Listen {
        Listen {
            host: None,
            port: None,
        }
    }

    /// Stop the server: it stops accepting connections, waits for the requests that are
    /// running and for their terminators, up to `http.shutdown_timeout`, and closes the
    /// connections.
    ///
    /// It does nothing when the server does not listen.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<()> {
    /// Server::listen().host("127.0.0.1").port(0).await?;
    /// Server::close().await;
    ///
    /// assert!(!Server::is_listening());
    /// # Ok(())
    /// # }
    /// ```
    pub async fn close() {
        let Some(running) = running().take() else {
            return;
        };

        // The loop may have ended alone: a failed send or join has nothing to stop.
        let _ = running.stop.send(true);
        let _ = running.task.await;
    }

    /// Tell if the server listens.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert!(!Server::is_listening());
    /// ```
    pub fn is_listening() -> bool {
        running().is_some()
    }

    /// The port that the server listens on.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(Server::get_port(), None); // it does not listen
    /// ```
    pub fn get_port() -> Option<u16> {
        running().as_ref().map(|running| running.address.port())
    }

    /// The host that the server listens on, as given to `listen()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(Server::get_host(), None); // it does not listen
    /// ```
    pub fn get_host() -> Option<String> {
        running().as_ref().map(|running| running.host.clone())
    }

    /// The address that the server listens on.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(Server::get_address_info(), None); // it does not listen
    /// ```
    pub fn get_address_info() -> Option<SocketAddr> {
        running().as_ref().map(|running| running.address)
    }

    /// Run a middleware in every request, before the ones of the routes, even in one
    /// without a route. They run in the order they are given, then the structs with
    /// `#[middleware(global)]`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Server::middleware(async |ctx: Context| {
    ///     ctx.response.header("X-Request-Id", ctx.request.id());
    ///
    ///     Ok(())
    /// });
    /// ```
    pub fn middleware(middleware: impl Middleware) {
        add_middleware(Arc::new(middleware));
        router::changed();
    }

    /// Give a store of sessions of the project a name, as Memcached, which
    /// `http.session.driver` chooses. It takes the place of a store of Athenna with the
    /// same name.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use std::time::Duration;
    ///
    /// use athenna_common::prelude::*;
    /// use athenna_config::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_http::{Identity, SessionStore, Write};
    ///
    /// struct Nowhere;
    ///
    /// impl SessionStore for Nowhere {
    ///     async fn read(&self, _: &str, _: Duration) -> Result<Option<String>> {
    ///         Ok(None)
    ///     }
    ///
    ///     async fn write(&self, _: &str, _: String, _: Duration, _: &Identity, _: Write) -> Result<()> {
    ///         Ok(())
    ///     }
    ///
    ///     async fn destroy(&self, _: &str) -> Result<()> {
    ///         Ok(())
    ///     }
    /// }
    ///
    /// Server::session_store("nowhere", Nowhere);
    /// Config::set("http.session.driver", "nowhere")?;
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn session_store(name: &str, store: impl crate::session::store::SessionStore) {
        crate::session::extend(name, store);
    }

    /// Change the limit of `http.rate_limit`, with what a configuration cannot have, as
    /// who it counts or a closure past the limit. What it does not change comes from
    /// `http.rate_limit`, and the limits of the routes take what they do not change from
    /// it too. `RateLimit::none()` turns the limit of `http.rate_limit` off.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Server::rate_limit(
    ///     RateLimit::per_minute(300)
    ///         .by(async |ctx: Context| ctx.request.header("x-api-key").map_or_else(|| ctx.request.ip(), ToString::to_string))
    ///         .on_exceeded(async |_: Context, key: String| {
    ///             athenna_logger::Log::warn(format!("{key} passed the limit"));
    ///         }),
    /// );
    /// ```
    pub fn rate_limit(limit: RateLimit) {
        crate::rate_limit::set_server_limit(limit);
    }

    /// Change the body of the answer of every request, before the interceptors of the
    /// routes.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Server::intercept(async |ctx: Context| {
    ///     Ok(json!({ "status": ctx.response.status_code(), "data": ctx.response.body() }))
    /// });
    /// ```
    pub fn intercept(interceptor: impl Interceptor) {
        add_interceptor(Arc::new(interceptor));
        router::changed();
    }

    /// Run a terminator after the answer of every request, before the terminators of the
    /// routes.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Server::terminate(async |ctx: Context| {
    ///     if ctx.response.status_code() >= 500 {
    ///         athenna_logger::Log::warn(format!("{} failed", ctx.request.base_url()));
    ///     }
    ///
    ///     Ok(())
    /// });
    /// ```
    pub fn terminate(terminator: impl Terminator) {
        add_terminator(Arc::new(terminator));
        router::changed();
    }

    /// The routes, one in each line, as `GET, HEAD /orders/:id (orders.show)`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/orders/:id", async |ctx: Context| ctx.response.send(json!({}))).name("orders.show");
    ///
    /// assert_eq!(Server::get_routes(), "GET, HEAD /orders/:id (orders.show)\n");
    /// ```
    pub fn get_routes() -> String {
        Route::list()
            .into_iter()
            .map(|route| {
                let name = route
                    .name
                    .map(|name| format!(" ({name})"))
                    .unwrap_or_default();

                format!("{} {}{name}\n", route.methods.join(", "), route.url)
            })
            .collect()
    }

    /// The OpenAPI 3.1 document of the routes: the section `openapi`, and each route with
    /// its [`RouteSchema`](crate::RouteSchema), its `///`, its tags and its security. A
    /// route with `.hide()` stays out.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/orders/:id", async |ctx: Context| ctx.response.send(json!({})))
    ///     .summary("Find an order")
    ///     .tags(["orders"]);
    ///
    /// let document = Server::get_swagger();
    ///
    /// assert_eq!(document["openapi"], "3.1.0");
    /// assert_eq!(document["paths"]["/orders/{id}"]["get"]["summary"], "Find an order");
    /// ```
    pub fn get_swagger() -> Value {
        openapi::document()
    }

    /// The OpenAPI document of [`get_swagger()`](Server::get_swagger), in YAML.
    ///
    /// # Errors
    ///
    /// When the document cannot become YAML.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
    ///
    /// assert!(Server::get_swagger_yaml()?.starts_with("openapi: \"3.1.0\""));
    /// # Ok::<(), Exception>(())
    /// ```
    #[cfg(feature = "yaml")]
    pub fn get_swagger_yaml() -> Result<String> {
        Ok(athenna_common::Parser::object_to_yaml_string(
            &openapi::document(),
        )?)
    }
}

/// The start of the server, made by [`Server::listen()`]. `.await` starts it.
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// # #[tokio::main]
/// # async fn main() -> Result<()> {
/// Server::listen().host("127.0.0.1").port(8080).await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "the server only starts with `.await`"]
pub struct Listen {
    host: Option<String>,
    port: Option<u16>,
}

impl Debug for Listen {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Listen")
            .field("host", &self.host)
            .field("port", &self.port)
            .finish()
    }
}

impl Listen {
    /// Listen on this address, instead of `http.host`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<()> {
    /// Server::listen().host("127.0.0.1").await?; // only this machine reaches it
    /// # Ok(())
    /// # }
    /// ```
    pub fn host(mut self, host: impl Into<String>) -> Self {
        self.host = Some(host.into());
        self
    }

    /// Listen on this port, instead of `http.port`. 0 takes a free one.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<()> {
    /// Server::listen().port(8080).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn port(mut self, port: u16) -> Self {
        self.port = Some(port);
        self
    }

    async fn run(self) -> Result<SocketAddr> {
        Route::register()?;

        if let Some(running) = running().as_ref() {
            return Err(Exception::new(format!(
                "The server already listens on {}.",
                running.address
            ))
            .code("E_SERVER_LISTENING"));
        }

        let config = Config::get::<HttpConfig>();
        let host = self.host.unwrap_or_else(|| config.host.clone());
        let port = self.port.unwrap_or(config.port);
        let listener = TcpListener::bind((host.as_str(), port))
            .await
            .map_err(|error| {
                Exception::new(format!(
                    "The server cannot listen on {host}:{port}: {error}."
                ))
                .code("E_SERVER_LISTEN")
            })?;
        let address = listener.local_addr()?;
        let (stop, stopped) = watch::channel(false);
        let limits = Limits {
            max_headers: config.max_headers,
            max_header_size: config.max_header_size,
            header_timeout: config.header_timeout,
            shutdown_timeout: config.shutdown_timeout,
        };
        let task = tokio::spawn(accept(listener, stopped, limits));
        let mut running = running();

        if running.is_some() {
            task.abort();

            return Err(
                Exception::new("The server was started twice at the same time.")
                    .code("E_SERVER_LISTENING"),
            );
        }

        *running = Some(Running {
            address,
            host,
            stop,
            task,
        });

        Ok(address)
    }
}

impl IntoFuture for Listen {
    type Output = Result<SocketAddr>;
    type IntoFuture = Pin<Box<dyn Future<Output = Result<SocketAddr>> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.run())
    }
}

#[derive(Debug, Clone, Copy)]
struct Limits {
    max_headers: usize,
    max_header_size: usize,
    header_timeout: Duration,
    shutdown_timeout: Duration,
}

/// Accept connections until `stopped`, then close them, gracefully up to the timeout.
async fn accept(listener: TcpListener, mut stopped: watch::Receiver<bool>, limits: Limits) {
    let mut builder = auto::Builder::new(TokioExecutor::new());

    builder
        .http1()
        .timer(HeaderTimer)
        .header_read_timeout(limits.header_timeout)
        .max_headers(limits.max_headers)
        // hyper refuses less than 8 KB.
        .max_buf_size(limits.max_header_size.max(8 * 1024));
    builder
        .http2()
        .timer(TokioTimer::new())
        .max_header_list_size(u32::try_from(limits.max_header_size).unwrap_or(u32::MAX));

    let graceful = GracefulShutdown::new();
    let mut connections = JoinSet::new();

    crate::stream::closing(false);

    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (stream, remote) = match accepted {
                    Ok(accepted) => accepted,
                    Err(_) => {
                        // Too many open files, as a rule: wait a little before trying again.
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        continue;
                    }
                };
                let connection = Connection {
                    remote: Some(remote),
                    local: stream.local_addr().ok(),
                    secure: false,
                };
                let service = service_fn(move |request| {
                    dispatch(request, connection).map(Ok::<_, Infallible>)
                });
                let served = builder
                    .serve_connection_with_upgrades(Wire::new(stream), service)
                    .into_owned();

                connections.spawn(graceful.watch(served));
            }
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
            _ = stopped.changed() => break,
        }
    }

    drop(listener);

    // The event streams end now, so the browsers reconnect to the next server.
    crate::stream::closing(true);

    let deadline = tokio::time::Instant::now() + limits.shutdown_timeout;

    tokio::select! {
        () = graceful.shutdown() => {}
        () = tokio::time::sleep_until(deadline) => {}
    }

    connections.abort_all();

    while connections.join_next().await.is_some() {}

    crate::upgrade::finish(deadline).await;

    // An event stream of a test, in the same process, never ends because of it.
    crate::stream::closing(false);

    // The terminators and the logs of the last requests, in the same time.
    AFTER.close();
    let _ = tokio::time::timeout_at(deadline, AFTER.wait()).await;
    AFTER.reopen();
}
