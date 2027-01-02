//! Hands the connection of a request over to another protocol, as a WebSocket, after the
//! answer 101. `athenna-websocket` uses it; a project never does.

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Instant;

use athenna_common::{Exception, Result, Value};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use http::Extensions;
use hyper::upgrade::OnUpgrade;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::task::TaskTracker;
use tracing::Instrument;

use crate::context::Context;
use crate::handler::{Closure, Handler, name_of};
use crate::request::Scope;
use crate::response::{Body, Response};
use crate::router::Route;
use crate::schema::RouteSchema;

/// The connections that left HTTP. hyper forgets them, so `Server::close()` waits here.
pub(crate) static OPEN: LazyLock<TaskTracker> = LazyLock::new(TaskTracker::new);

/// The headers of an answer 101, which an error in its place does not have.
pub(crate) const HEADERS: [&str; 4] = [
    "connection",
    "upgrade",
    "sec-websocket-accept",
    "sec-websocket-protocol",
];

/// What a connection reads and writes, after HTTP.
pub trait Io: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Io for T {}

/// Where the connection comes from, once the answer 101 left.
pub(crate) enum Source {
    Server(OnUpgrade),
    #[cfg(feature = "testing")]
    Test(tokio::sync::oneshot::Receiver<tokio::io::DuplexStream>),
}

/// The source of the connection of a request, which only one answer may take.
pub(crate) struct Slot(Option<Mutex<Option<Source>>>);

impl Slot {
    /// hyper gives the source only to a request that asks for another protocol.
    pub(crate) fn of(extensions: &mut Extensions) -> Self {
        let source = extensions.remove::<OnUpgrade>().map(Source::Server);
        #[cfg(feature = "testing")]
        let source = source.or_else(|| {
            extensions
                .remove::<crate::testing::UpgradeSeed>()
                .and_then(|seed| seed.take())
                .map(Source::Test)
        });

        Self(source.map(|source| Mutex::new(Some(source))))
    }

    fn take(&self) -> Option<Source> {
        self.0
            .as_ref()?
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

impl Source {
    /// Wait for the answer 101 to leave. Nothing when another answer left in its place.
    async fn connection(self) -> Option<Box<dyn Io>> {
        match self {
            Self::Server(upgrade) => {
                let connection = upgrade.await.ok()?;

                Some(Box::new(TokioIo::new(connection)))
            }
            #[cfg(feature = "testing")]
            Self::Test(connection) => Some(Box::new(connection.await.ok()?)),
        }
    }
}

type Run = Box<dyn FnOnce(Box<dyn Io>, Upgraded) -> BoxFuture<'static, ()> + Send>;

/// The answer 101, which starts its work only if it is the one that leaves.
pub(crate) struct Switch {
    source: Source,
    run: Run,
}

impl Switch {
    /// Wait for the connection in a task of its own, and run the work with it.
    pub(crate) fn start(self, ctx: &Context) {
        let ctx = ctx.clone();
        let span = tracing::Span::current();

        OPEN.spawn(
            async move {
                if let Some(io) = self.source.connection().await {
                    let upgraded = Upgraded {
                        ctx,
                        since: Instant::now(),
                    };

                    (self.run)(io, upgraded).await;
                }
            }
            .instrument(span),
        );
    }
}

/// The request whose connection left HTTP.
pub struct Upgraded {
    ctx: Context,
    since: Instant,
}

impl Upgraded {
    /// Run the code of the project, which knows the host of the request. A panic is an
    /// error.
    ///
    /// # Errors
    ///
    /// The ones of the code, and its panic.
    #[doc(hidden)]
    pub async fn run(&self, work: impl Future<Output = Result<()>>) -> Result<()> {
        let work = AssertUnwindSafe(work).catch_unwind();

        Scope::Origin(self.ctx.request.origin())
            .run(work)
            .await
            .unwrap_or_else(|panic| Err(crate::dispatch::stopped(panic.as_ref())))
    }

    /// Give an error to the handler of errors, whose answer is dropped.
    #[doc(hidden)]
    pub async fn report(&self, error: Exception) {
        crate::dispatch::report(self.ctx.clone(), error).await;
    }

    /// Wait until the server closes.
    #[doc(hidden)]
    pub async fn closing(&self) {
        crate::stream::closed().await;
    }

    /// Write the end of the connection to the channel of `http.logger`.
    #[doc(hidden)]
    pub fn log(&self, code: u16) {
        crate::dispatch::log_end(&self.ctx, code, self.since.elapsed());
    }
}

/// Answer 101 and run the work with the connection. Nothing when the connection cannot
/// leave HTTP, as on HTTP/2 and on AWS Lambda.
#[doc(hidden)]
pub fn upgrade<S, F, Fut>(ctx: &Context<S>, run: F) -> Option<Response>
where
    S: RouteSchema,
    F: FnOnce(Box<dyn Io>, Upgraded) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let source = ctx.request.parts.upgrade.take()?;
    let switch = Switch {
        source,
        run: Box::new(move |io, upgraded| run(io, upgraded).boxed()),
    };

    ctx.response.status(101);

    Some(
        ctx.response
            .answer(Body::Upgrade(switch), None, Value::Null),
    )
}

/// Add the route of a socket: a `GET` that `route:list` shows as `WS`, with the name of `H`,
/// out of the OpenAPI document.
#[doc(hidden)]
pub fn route<H, S, F>(path: &str, handler: F) -> Route
where
    S: RouteSchema,
    F: Handler<Closure<S>>,
{
    Route::socket(path, name_of::<H>(), handler)
}

/// Keep the path of a route out of the prefixes of its groups, and the route out of OpenAPI.
/// `H` is the handler that `route:list` shows.
#[doc(hidden)]
pub fn rooted<H>(route: Route) -> Route {
    route.rooted(name_of::<H>())
}

/// Add routes that belong to none of the open groups.
#[doc(hidden)]
pub fn outside_groups<T>(routes: impl FnOnce() -> T) -> T {
    crate::router::outside_groups(routes)
}

/// Give an error to the handler of errors, in a connection that stays open.
#[doc(hidden)]
pub async fn report(ctx: &Context, error: Exception) {
    crate::dispatch::report(ctx.clone(), error).await;
}

/// Write an error without a request in the log of the errors.
#[doc(hidden)]
pub fn log(error: &Exception) {
    athenna_logger::Log::channel_or_vanilla("exception").error(error.to_log());
}

/// Wait for a step, and turn its panic into an error.
#[doc(hidden)]
pub async fn caught<T>(step: impl Future<Output = Result<T>>) -> Result<T> {
    crate::dispatch::caught(step).await
}

/// The JSON of an error as the client may see it.
#[doc(hidden)]
pub fn shown(error: &Exception) -> Value {
    let debug = athenna_config::Config::get::<athenna_config::App>().debug;

    crate::exception_handler::body_of(error, debug)
}

/// The host and the port of the request, after the trusted proxies.
#[doc(hidden)]
pub fn host<S: RouteSchema>(ctx: &Context<S>) -> &str {
    ctx.request.parts.host.as_str()
}

/// A header as it came, even when the schema of the route has its own headers.
#[doc(hidden)]
pub fn header<'a, S: RouteSchema>(ctx: &'a Context<S>, name: &str) -> Option<&'a str> {
    ctx.request.parts.headers.map.get(name)?.to_str().ok()
}

/// Tell if a text matches a pattern where `*` is any text.
#[doc(hidden)]
pub fn matches(pattern: &str, text: &str) -> bool {
    crate::dispatch::matches_pattern(pattern, text)
}

/// Wait for the connections that left HTTP, until the deadline.
pub(crate) async fn finish(deadline: tokio::time::Instant) {
    OPEN.close();
    // Past the time, the process ends with them.
    let _ = tokio::time::timeout_at(deadline, OPEN.wait()).await;
    OPEN.reopen();
}
