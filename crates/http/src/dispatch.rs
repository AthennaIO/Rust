//! How a request runs: its route, its body, its middlewares, its method, its interceptors,
//! the answer and its terminators.

use std::any::Any;
use std::borrow::Cow;
use std::cell::RefCell;
use std::error::Error;
use std::future::{Future, poll_fn};
use std::net::SocketAddr;
use std::panic::AssertUnwindSafe;
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use athenna_common::{Exception, Result, Value};
use athenna_config::{Config, Section};
use athenna_logger::{Log, RequestLog};
use bytes::Bytes;
use futures_util::FutureExt;
use http::header::{CONTENT_TYPE, Entry};
use http::{HeaderMap, Method};
use http_body_util::{BodyExt, Full};
use smallvec::SmallVec;
#[cfg(feature = "testing")]
use tokio::sync::oneshot;
use tokio::task::JoinError;
use tokio_util::task::TaskTracker;
use tracing::{Instrument, Span};

use crate::body::{self, Streamed};
use crate::config::HttpConfig;
use crate::context::{Context, Data, Next, error_context};
use crate::cors::CorsRequest;
use crate::exception_handler::{self, internal};
use crate::exceptions::{BadRequestException, HttpException, ServiceUnavailableException};
use crate::handler::Endpoint;
use crate::helmet::{self, CspNonce, Helmet};
use crate::middleware::{AnyInterceptor, AnyMiddleware, AnyTerminator};
use crate::rate_limit::{self, RateLimit};
use crate::request::{Headers, Params, Received, Request, RequestParts, Scope, not_found};
use crate::response::{Guarded, HttpBody, Response, Sent, Taken};
use crate::router::{self, Compiled, Limits, Matched, Table, path::Miss};
use crate::schema::Untyped;
use crate::session::Session;
use crate::static_files::{self, StaticFile};
use crate::trust::{self, Origin};
use crate::upload::{self, FormLimits};

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Where a request came from.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Connection {
    pub(crate) remote: Option<SocketAddr>,
    pub(crate) local: Option<SocketAddr>,
    pub(crate) secure: bool,
}

/// The terminators and the logs that still run, so `Server::close()` waits for them.
pub(crate) static AFTER: LazyLock<TaskTracker> = LazyLock::new(TaskTracker::new);

/// Tells when the terminators and the log of a request finished, so a test sees them.
#[cfg(feature = "testing")]
#[derive(Clone)]
pub(crate) struct Finished(Arc<std::sync::Mutex<Option<oneshot::Receiver<()>>>>);

#[cfg(feature = "testing")]
impl Finished {
    /// Wait for the terminators and the log of the request.
    pub(crate) async fn wait(&self) {
        let receiver = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();

        if let Some(receiver) = receiver {
            let _ = receiver.await;
        }
    }
}

/// How far a request went before its middlewares.
enum Stage {
    /// It has its route and its body.
    Ready,
    /// No route has its method and its path. The global middlewares still run, then the
    /// 404.
    NoRoute(Exception),
    /// It failed before the middlewares, as a body too big.
    Failed(Exception),
    /// A preflight of CORS, answered before the routes and their middlewares.
    Preflight,
    /// A file of `http.static_files`, after the global middlewares.
    Static(Arc<StaticFile>),
}

/// The configuration as a request read it.
#[derive(Clone)]
struct Settings {
    config: Section<HttpConfig>,
    /// The version of the configuration before it was read, so a change after it is seen.
    version: u64,
}

impl Settings {
    fn read() -> Self {
        Self {
            version: athenna_config::__private::version(),
            config: Config::get::<HttpConfig>(),
        }
    }
}

/// A request with its route and its body, ready to run.
struct Prepared {
    ctx: Context,
    table: Option<Arc<Table>>,
    route: Option<Arc<Compiled>>,
    stage: Stage,
    only_head: bool,
    settings: Settings,
}

/// Answer a request. It never fails: an error becomes the answer of the handler of
/// errors.
///
/// Everything after the body runs to its end, so the method, its interceptors, its
/// terminators and its log finish even when the client goes away.
///
/// What comes before the first wait runs here, so the future has room for nothing of it.
pub(crate) fn dispatch<B>(
    request: http::Request<B>,
    connection: Connection,
) -> impl Future<Output = http::Response<HttpBody>> + Send
where
    B: http_body::Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    let (mut head, body) = request.into_parts();
    // Read once, as each read costs a little. The code of the project may change it, so what
    // comes after the method reads it again when it is another version.
    let settings = Settings::read();
    let config = &settings.config;
    let origin = trust::resolve(
        config,
        &mut head.headers,
        head.uri.authority().map(http::uri::Authority::as_str),
        connection,
    );
    let cors = CorsRequest::read(&config.cors, &head.method, &head.uri, &head.headers);
    let begun = begin(&settings, head, connection, origin, cors.is_preflight());
    let parts = &begun.ctx.request.parts;
    let id = parts.id.clone();
    let span = tracing::info_span!(
        "request",
        id = id.as_str(),
        method = parts.method.as_str(),
        path = parts.uri.path(),
        route = parts.route.as_ref().map(|route| route.url.as_str()),
    );

    let answer = match ready(&settings, begun, &body) {
        Step::Ready(prepared) => Answering::Now(whole(prepared)),
        Step::Waits(begun) => Answering::Later(Box::pin(async move {
            whole(prepare(settings, begun, body).await).await
        })),
    };

    answer.instrument(span).map(move |answer| {
        let mut response = answer.unwrap_or_else(|_| {
            let mut response = plain_internal();
            let config = Config::get::<HttpConfig>();

            helmet::write(response.headers_mut(), &config.helmet, None, None);
            write_id(response.headers_mut(), &config, id.as_bytes());
            response
        });

        cors.write(response.headers_mut());
        response
    })
}

/// The answer of a request that is ready, or of one that waits for something first, as its
/// body. Each connection keeps one, so what is big is behind a pointer.
enum Answering<F: Future<Output: Send> + Send + 'static> {
    Now(Whole<F>),
    Later(Pin<Box<dyn Future<Output = F::Output> + Send>>),
}

impl<F: Future<Output: Send> + Send + 'static> Future for Answering<F> {
    type Output = F::Output;

    fn poll(self: Pin<&mut Self>, context: &mut TaskContext<'_>) -> Poll<F::Output> {
        match self.get_mut() {
            Self::Now(whole) => Pin::new(whole).poll(context),
            Self::Later(answer) => answer.as_mut().poll(context),
        }
    }
}

/// Everything after the body, which runs to its end.
fn whole(
    prepared: Prepared,
) -> Whole<impl Future<Output = std::thread::Result<http::Response<HttpBody>>> + Send + 'static> {
    let work = Scope::Request(Arc::clone(&prepared.ctx.request.parts)).run(pipeline(prepared));

    // After a write, the reads of this request stay on the primary database.
    #[cfg(feature = "database")]
    let work = athenna_database::__private::sticky(work);

    Whole(Some(Box::pin(AssertUnwindSafe(work).catch_unwind())))
}

/// A future that always runs to its end: dropped before it, as when the client goes away,
/// the rest of it runs in a task of its own. The others need no task, which costs more than
/// a small method.
struct Whole<F: Future<Output: Send> + Send + 'static>(Option<Pin<Box<F>>>);

impl<F: Future<Output: Send> + Send + 'static> Future for Whole<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, context: &mut TaskContext<'_>) -> Poll<F::Output> {
        let Some(future) = &mut self.0 else {
            return Poll::Pending;
        };
        let polled = future.as_mut().poll(context);

        if polled.is_ready() {
            self.0 = None;
        }

        polled
    }
}

impl<F: Future<Output: Send> + Send + 'static> Drop for Whole<F> {
    fn drop(&mut self) {
        if let Some(rest) = self.0.take()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            // Its answer is dropped there, and its body still runs the terminators.
            runtime.spawn(rest.in_current_span());
        }
    }
}

/// Write the headers of security of an answer: the ones of the answer, then of the route,
/// then of `http.helmet`.
fn secure(
    headers: &mut HeaderMap,
    section: &Section<HttpConfig>,
    response: &Response,
    (own, nonce): (Option<Helmet>, Option<CspNonce>),
    route: Option<&Helmet>,
) {
    let config = &section.helmet;

    // The nonces of `http.helmet` are of the pages.
    let nonces = |helmet: Option<&Helmet>| {
        config.nonces(helmet)
            && (config.is_page(headers) || helmet.is_some_and(Helmet::has_own_nonces))
    };

    if own.is_none() && route.is_none() && nonce.is_none() && !nonces(None) {
        return helmet::write_default(headers, section);
    }

    let helmet = match (own, route) {
        (Some(mut own), Some(route)) => {
            own.inherit(route);
            Some(own)
        }
        (own, route) => own.or_else(|| route.cloned()),
    };
    // A nonce that the method asked for is always allowed.
    let nonce = match nonce {
        Some(nonce) => Some(nonce),
        None if nonces(helmet.as_ref()) => Some(response.csp_nonce()),
        None => None,
    };

    helmet::write(headers, config, helmet.as_ref(), nonce.as_ref());
}

/// Write the id of the request, which every answer has, an error too.
fn write_id(headers: &mut HeaderMap, config: &HttpConfig, id: &[u8]) {
    if config.request_id.echo
        && let Some(name) = id_header(&config.request_id.header)
        && let Ok(Entry::Vacant(place)) = headers.try_entry(name)
        && let Ok(id) = http::HeaderValue::from_bytes(id)
    {
        place.insert(id);
    }
}

thread_local! {
    /// The last `http.request_id.header` and its name, so no answer reads the text again.
    static ID_HEADER: RefCell<(String, Option<http::HeaderName>)> =
        const { RefCell::new((String::new(), None)) };
}

/// The name of the header with the id of a request.
fn id_header(text: &str) -> Option<http::HeaderName> {
    ID_HEADER.with_borrow_mut(|kept| {
        if kept.0 != text {
            *kept = (
                text.to_string(),
                http::HeaderName::from_bytes(text.as_bytes()).ok(),
            );
        }

        kept.1.clone()
    })
}

thread_local! {
    /// The schema of every request, before the one of its route.
    static UNTYPED: Arc<Untyped> = Arc::new(Untyped);
}

/// A request with its route, before its body.
struct Begun {
    ctx: Context,
    table: Option<Arc<Table>>,
    found: Lookup,
}

/// Find the route of a request. It waits for nothing, so what it uses does not stay in the
/// future of the request.
fn begin(
    settings: &Settings,
    mut head: http::request::Parts,
    connection: Connection,
    origin: Origin,
    preflight: bool,
) -> Begun {
    let config: &HttpConfig = &settings.config;
    #[cfg(feature = "testing")]
    let session = Session::seeded(
        head.extensions
            .get::<crate::testing::SessionSeed>()
            .map(|seed| seed.0.clone()),
    );
    #[cfg(not(feature = "testing"))]
    let session = Session::default();
    let mut parts = RequestParts {
        origin: OnceLock::new(),
        id: origin.id,
        method: head.method,
        uri: head.uri,
        version: head.version,
        host: origin.host,
        secure: origin.secure,
        client: origin.client,
        remote: connection.remote,
        local: connection.local,
        headers: Headers::new(head.headers),
        params: Params::new(Arc::default(), SmallVec::new()),
        query: OnceLock::new(),
        received: OnceLock::new(),
        route: None,
        validated: OnceLock::new(),
        streamed: OnceLock::new(),
        counted: OnceLock::new(),
        session: session.clone(),
        write_only: OnceLock::new(),
        upgrade: crate::upgrade::Slot::of(&mut head.extensions),
    };
    let (table, found) = if !trust::host_allowed(config, settings.version, parts.host.as_str()) {
        (
            None,
            Lookup::Failed(BadRequestException::new(
                "The host of the request is not trusted.",
            )),
        )
    } else if preflight {
        (None, Lookup::Preflight)
    } else {
        match router::table() {
            Err(error) => (None, Lookup::Failed(error)),
            Ok(table) => {
                let found = match table.find(&parts.method, parts.uri.path()) {
                    Err(Miss::NotFound) => Lookup::Missing,
                    Err(Miss::BadUrl) => Lookup::Failed(bad_url(parts.uri.path())),
                    Ok(matched) => found_route(config, &mut parts, matched),
                };

                (Some(table), found)
            }
        }
    };

    let parts = Arc::new(parts);
    // What may still find another route makes its own, so nobody else has the parts yet.
    let response = if matches!(found, Lookup::Missing) {
        Response::new()
    } else {
        response_of(&parts, table.as_deref())
    };

    Begun {
        ctx: Context {
            request: Request {
                parts,
                schema: UNTYPED.with(Arc::clone),
            },
            response,
            data: Data::default(),
            session,
            next: Next::default(),
        },
        table,
        found,
    }
}

/// The answer of a request that has its route, or none.
fn response_of(parts: &Arc<RequestParts>, table: Option<&Table>) -> Response {
    let request = Some(Arc::clone(parts));
    let Some(route) = &parts.route else {
        return Response::of(request, None, false);
    };
    let intercepted = !route.interceptors.is_empty()
        || table.is_some_and(|table| !table.globals.interceptors.is_empty());

    Response::of(request, route.answers.clone(), intercepted)
}

/// What answers a path without a route: a file of `public/`, then one of a disk with a
/// `mount`, then a fallback, then a 404.
async fn without_route(config: &HttpConfig, ctx: &mut Context, table: Option<&Table>) -> Lookup {
    let parts = &ctx.request.parts;

    if let Some(file) = static_files::find(&parts.method, parts.uri.path()).await {
        return Lookup::Static(file);
    }

    #[cfg(feature = "storage")]
    if let Some(mounted) = static_files::mounted(&parts.method, &parts.uri).await {
        return match mounted {
            Ok(file) => Lookup::Static(file),
            Err(error) => Lookup::Failed(error),
        };
    }

    let found = table.map_or(Ok(None), |table| {
        table.fallback(&parts.method, parts.uri.path())
    });
    let original = parts.uri.path_and_query().map_or("/", |path| path.as_str());

    match found {
        Ok(Some(matched)) => match Arc::get_mut(&mut ctx.request.parts) {
            Some(parts) => {
                Span::current().record("route", matched.route.url.as_str());

                found_route(config, parts, matched)
            }
            // Nobody has the request before its route.
            None => Lookup::Failed(Exception::new("The request was shared before its route.")),
        },
        Ok(None) => Lookup::NoRoute(not_found(&parts.method, original)),
        Err(_) => Lookup::Failed(bad_url(parts.uri.path())),
    }
}

/// What a request with its route does next.
enum Step {
    Ready(Prepared),
    Waits(Begun),
}

/// The request when it has nothing to wait for, as most `GET`: its route has no limit to count
/// and it has no body. The others come back for [`prepare`].
fn ready<B: http_body::Body>(settings: &Settings, begun: Begun, body: &B) -> Step {
    let is_ready = matches!(
        &begun.found,
        Lookup::Found {
            limits,
            rate_limited: false,
            ..
        } if !limits.stream
    ) && body.is_end_stream()
        && !rate_limit::is_global(&settings.config)
        && !is_multipart(&begun.ctx.request.parts.headers.map);

    match begun.found {
        Lookup::Found { route, .. } if is_ready => Step::Ready(Prepared {
            only_head: begun.ctx.request.parts.method == Method::HEAD,
            ctx: begun.ctx,
            table: begun.table,
            route: Some(route),
            stage: Stage::Ready,
            settings: settings.clone(),
        }),
        found => Step::Waits(Begun { found, ..begun }),
    }
}

/// Count the request and read its body.
async fn prepare<B>(settings: Settings, begun: Begun, body: B) -> Prepared
where
    B: http_body::Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    let Begun {
        mut ctx,
        table,
        mut found,
    } = begun;
    let config: &HttpConfig = &settings.config;
    let body_limit = config.body_limit;
    let upload_limit = config.uploads.limit;
    let body_timeout = config.body_timeout;
    let only_head = ctx.request.parts.method == Method::HEAD;

    if matches!(found, Lookup::Missing) {
        found = Box::pin(without_route(config, &mut ctx, table.as_deref())).await;
        ctx.response = response_of(&ctx.request.parts, table.as_deref());
    }

    // The limit of `http.rate_limit`, or the ones of the route that need no closure,
    // count the request before its body is read, so a client past them costs nothing more.
    let limited = match &found {
        Lookup::NoRoute(_)
        | Lookup::Static(_)
        | Lookup::Found {
            rate_limited: false,
            ..
        } if !rate_limit::is_global(config) => None,
        Lookup::NoRoute(_) | Lookup::Static(_) => Some(None),
        Lookup::Found {
            rate_limited: false,
            ..
        } => Some(None),
        Lookup::Found { rate_limits, .. } => Some(Some(rate_limits.clone())),
        Lookup::Failed(_) | Lookup::Limited { .. } | Lookup::Preflight | Lookup::Missing => None,
    };

    if let Some(own) = limited {
        found = match (Box::pin(counted(&ctx, own)).await, found) {
            // The route keeps its headers, as in a 413 of its body.
            (Err(error), Lookup::Found { route, .. }) => Lookup::Limited { route, error },
            (Err(error), _) => Lookup::Failed(error),
            (Ok(early), found) => {
                // Its middlewares know what was counted, so they count it no more.
                if !early.is_empty() {
                    let _ = ctx.request.parts.counted.set(early);
                }

                found
            }
        };
    }

    let (route, stage) = match found {
        Lookup::Failed(error) => (None, Stage::Failed(error)),
        Lookup::Limited { route, error } => (Some(route), Stage::Failed(error)),
        Lookup::Preflight => (None, Stage::Preflight),
        Lookup::Missing => (
            None,
            Stage::NoRoute(Exception::new("The route was not looked up.")),
        ),
        Lookup::NoRoute(error) => (None, Stage::NoRoute(error)),
        Lookup::Static(file) => (None, Stage::Static(Arc::new(file))),
        // The method reads the body in pieces, as it arrives.
        Lookup::Found { route, limits, .. } if limits.stream => {
            let limit = limits.upload.unwrap_or(upload_limit);
            let headers = &ctx.request.parts.headers.map;
            let stage = match body::frames(body, headers, limit, body_timeout) {
                Ok(frames) => {
                    let _ = ctx
                        .request
                        .parts
                        .streamed
                        .set(Arc::new(Streamed::new(frames)));

                    Stage::Ready
                }
                Err(error) => Stage::Failed(error),
            };

            (Some(route), stage)
        }
        Lookup::Found { route, limits, .. } => {
            let headers = &ctx.request.parts.headers.map;
            let read = match form_limits(headers, limits.body.unwrap_or(body_limit)) {
                Some(form) => {
                    let limit = limits.upload.unwrap_or(upload_limit);

                    Box::pin(read_form(body, headers, limit, body_timeout, &form)).await
                }
                // Most requests have no body, as a `GET`. Reading one is in a box, so the
                // others have no room for it in their future, which each connection keeps.
                None if body.is_end_stream() => Ok(None),
                None => {
                    let limit = limits.body.unwrap_or(body_limit);

                    Box::pin(read_body(body, headers, limit, body_timeout)).await
                }
            };
            let stage = match read {
                Ok(read) => {
                    // The body is read once, so the slot is empty.
                    if let Some(read) = read {
                        let _ = ctx.request.parts.received.set(read);
                    }

                    Stage::Ready
                }
                Err(error) => Stage::Failed(error),
            };

            (Some(route), stage)
        }
    };

    Prepared {
        ctx,
        table,
        route,
        stage,
        only_head,
        settings,
    }
}

/// The limits of a form with files, when the request has one and `http.uploads` is on.
fn form_limits(headers: &HeaderMap, fields_bytes: usize) -> Option<FormLimits> {
    if !is_multipart(headers) {
        return None;
    }

    let config = Config::get::<HttpConfig>();
    let uploads = &config.uploads;

    uploads.enabled.then(|| FormLimits {
        fields_bytes,
        max_files: uploads.max_files,
        max_fields: uploads.max_fields,
        folder: uploads.dir.clone(),
    })
}

/// Count the request with the limit of `http.rate_limit`, or with the limits of its
/// route that need no closure, which it gives back. Its closures run within
/// `http.timeout`, and a panic of one fails the request.
async fn counted(ctx: &Context, own: Option<Vec<Arc<RateLimit>>>) -> Result<Vec<Arc<RateLimit>>> {
    let timeout = Config::get::<HttpConfig>().timeout;
    let counting = caught(async {
        match own {
            Some(own) => rate_limit::early(ctx, &own).await,
            None => rate_limit::global(ctx).await.map(|()| Vec::new()),
        }
    });

    match timeout {
        Some(timeout) => tokio::time::timeout(timeout, counting)
            .await
            .unwrap_or_else(|_| {
                Err(
                    ServiceUnavailableException::new("The request took too long.")
                        .code("E_TIMEOUT"),
                )
            }),
        None => counting.await,
    }
}

/// The answer to a path that is not valid percent encoding, as `%zz`.
fn bad_url(path: &str) -> Exception {
    BadRequestException::new(format!("'{path}' is not a valid url component"))
}

/// The answer to a parameter longer than `http.max_param_length`.
fn too_long() -> Exception {
    HttpException::new("The URL is too long.")
        .status(414)
        .code("E_URI_TOO_LONG")
}

/// The route of a request, with its parameters in the parts.
fn found_route(config: &HttpConfig, parts: &mut RequestParts, matched: Matched<'_>) -> Lookup {
    if matched.params.longest() > config.max_param_length {
        return Lookup::Failed(too_long());
    }

    parts.params = matched.params;
    parts.route = Some(Arc::clone(matched.route));

    Lookup::Found {
        route: Arc::clone(matched.route),
        limits: matched.route.limits,
        rate_limited: matched.route.rate_limited,
        rate_limits: matched.route.rate_limits.clone(),
    }
}

/// Read a body into memory: a JSON, a form or a text. Nothing when it has none.
async fn read_body<B>(
    body: B,
    headers: &HeaderMap,
    limit: usize,
    body_timeout: Option<Duration>,
) -> Result<Option<Received>>
where
    B: http_body::Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    let raw = body::read(body, headers, limit, body_timeout).await?;

    if raw.is_empty() {
        return Ok(None);
    }

    Ok(Some(Received {
        body: Arc::new(parse(headers, &raw)?),
        raw,
        uploads: None,
    }))
}

/// Read a form with files: its fields into memory, and its files into temporary files.
/// The raw body stays empty.
async fn read_form<B>(
    body: B,
    headers: &HeaderMap,
    limit: usize,
    body_timeout: Option<Duration>,
    form: &FormLimits,
) -> Result<Option<Received>>
where
    B: http_body::Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    let content_type = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let frames = body::frames(body, headers, limit, body_timeout)?;
    let (body, uploads) = upload::read(frames, content_type, form).await?;

    Ok(Some(Received {
        body: Arc::new(body),
        raw: Bytes::new(),
        uploads: Some(Arc::new(uploads)),
    }))
}

/// What the router found for a request, before its body is read.
enum Lookup {
    /// No route has the path: what else may answer is not known yet.
    Missing,
    Failed(Exception),
    Preflight,
    NoRoute(Exception),
    /// A file of `http.static_files`, for a path without a route.
    Static(StaticFile),
    Found {
        route: Arc<Compiled>,
        limits: Limits,
        rate_limited: bool,
        rate_limits: Vec<Arc<RateLimit>>,
    },
    /// A route whose limit the client passed, before its body.
    Limited {
        route: Arc<Compiled>,
        error: Exception,
    },
}

/// The middlewares, the method, the interceptors, and the answer, whose body runs the
/// terminators and the log when it ends.
async fn pipeline(prepared: Prepared) -> http::Response<HttpBody> {
    let Prepared {
        ctx,
        table,
        route,
        stage,
        only_head,
        settings: Settings {
            mut config,
            version,
        },
    } = prepared;
    let globals = table.as_deref().map(|table| &table.globals);
    let compiled = route.as_deref();
    let global_middlewares = globals
        .map(|known| known.middlewares.as_slice())
        .unwrap_or_default();
    let route_middlewares = compiled
        .map(|route| route.middlewares.as_slice())
        .unwrap_or_default();

    if let Some(route) = compiled {
        for (key, value, json) in &route.data {
            ctx.data
                .insert(key.clone(), Arc::clone(value), json.clone());
        }
    }

    let timeout = compiled
        .and_then(|route| route.limits.timeout)
        .unwrap_or(config.timeout);

    match stage {
        Stage::Ready
            if let Some(route) = compiled
                && global_middlewares.is_empty()
                && route_middlewares.is_empty() =>
        {
            run_within(run_method(&*route.endpoint, &ctx), &ctx, timeout).await;
        }
        Stage::Ready => {
            let chain = Chain {
                middlewares: global_middlewares
                    .iter()
                    .chain(route_middlewares)
                    .cloned()
                    .collect(),
                end: compiled.map_or(End::Nothing, |route| {
                    End::Method(Arc::clone(&route.endpoint))
                }),
            };

            run_within(run(chain, &ctx), &ctx, timeout).await;
        }
        Stage::NoRoute(error) => {
            let chain = Chain {
                middlewares: global_middlewares.to_vec(),
                end: End::Missing(error),
            };

            run_within(run(chain, &ctx), &ctx, timeout).await;
        }
        Stage::Static(file) => {
            let chain = Chain {
                middlewares: global_middlewares.to_vec(),
                end: End::Static(file),
            };

            run_within(run(chain, &ctx), &ctx, timeout).await;
        }
        Stage::Failed(error) => fail(&ctx, error).await,
        Stage::Preflight => {
            let _ = ctx.response.status(204).send(());
        }
    }

    let interceptors: Vec<Arc<dyn AnyInterceptor>> = globals
        .map(|known| known.interceptors.as_slice())
        .unwrap_or_default()
        .iter()
        .chain(
            compiled
                .map(|route| route.interceptors.as_slice())
                .unwrap_or_default(),
        )
        .cloned()
        .collect();

    if let Err(error) = intercept(&interceptors, &ctx).await {
        // The answer is written again by the handler of errors, and the interceptors see it.
        ctx.response.reset_for_error();
        fail(&ctx, error).await;

        if let Err(error) = intercept(&interceptors, &ctx).await {
            Log::channel_or_vanilla("exception").error(error.to_log());
        }
    }

    let terminators: Vec<Arc<dyn AnyTerminator>> = globals
        .map(|known| known.terminators.as_slice())
        .unwrap_or_default()
        .iter()
        .chain(
            compiled
                .map(|route| route.terminators.as_slice())
                .unwrap_or_default(),
        )
        .cloned()
        .collect();

    // The method, or another task, may have changed it.
    if athenna_config::__private::version() != version {
        config = Config::get::<HttpConfig>();
    }

    // Only a terminator and the log read the headers after the answer.
    let pending = !terminators.is_empty() || log_channel(&config, &ctx).is_some();
    let taken = match ctx.response.take(only_head, pending, &ctx) {
        Ok(taken) => taken,
        Err(problem) => {
            // The answer cannot be sent as it is, so the handler writes another one.
            ctx.response.reset();
            fail(&ctx, problem).await;

            ctx.response
                .take(only_head, pending, &ctx)
                .unwrap_or_else(|_| Taken {
                    response: plain_internal().map(Sent::Boxed),
                    helmet: None,
                    nonce: None,
                })
        }
    };
    #[cfg(feature = "testing")]
    let (done, finished) = oneshot::channel();
    let ctx_response = ctx.response.clone();
    let after = After {
        ctx,
        terminators,
        pending,
        #[cfg(feature = "testing")]
        done,
    };
    let (mut head, body) = taken.response.into_parts();

    let id = after.ctx.request.parts.id.as_bytes();
    let helmet = compiled.and_then(|route| route.helmet.as_ref());
    let is_default = taken.helmet.is_none() && taken.nonce.is_none() && helmet.is_none();

    if !(is_default && helmet::write_json(&mut head.headers, &config, id)) {
        write_id(&mut head.headers, &config, id);
        secure(
            &mut head.headers,
            &config,
            &ctx_response,
            (taken.helmet, taken.nonce),
            helmet,
        );
    }

    #[cfg(feature = "testing")]
    let head = {
        let mut head = head;

        head.extensions
            .insert(Finished(Arc::new(std::sync::Mutex::new(Some(finished)))));
        head.extensions
            .insert(crate::testing::SessionSaved(after.ctx.session.saved()));
        head
    };

    // A body that no method took goes away before the answer, so the connection never
    // waits for it.
    after.ctx.request.release_stream();

    let after = after.pending();

    // The request goes away before the answer leaves, so the connection reads the next one
    // in the same memory. A body in pieces may still use the files of the request.
    let body = if after.is_none() && matches!(body, Sent::Full(_)) && ctx_response.is_alone() {
        body.boxed()
    } else {
        Guarded::new(body, ctx_response, Span::current(), after).boxed()
    };

    http::Response::from_parts(head, body)
}

/// The middlewares of a request, and what comes after them.
struct Chain {
    middlewares: Vec<Arc<dyn AnyMiddleware>>,
    end: End,
}

/// What comes after the middlewares.
enum End {
    /// The method of the route.
    Method(Arc<dyn Endpoint>),
    /// No route has the method and the path: the 404.
    Missing(Exception),
    /// A file of `http.static_files`.
    Static(Arc<StaticFile>),
    /// Nothing, as a route without a method.
    Nothing,
}

/// The place of a middleware in its chain, which `ctx.next()` runs from.
pub(crate) struct Link {
    chain: Arc<Chain>,
    after: usize,
    /// The rest ran, or the chain went on without it.
    called: AtomicBool,
}

impl Link {
    /// Run the middlewares after this one and the method, once.
    pub(crate) async fn run(&self, ctx: Context) {
        if self.called.swap(true, Ordering::AcqRel) {
            return;
        }

        run_from(Arc::clone(&self.chain), self.after, ctx).await;
    }
}

/// Run a method without a middleware before it.
async fn run_method(endpoint: &dyn Endpoint, ctx: &Context) {
    let called = caught(endpoint.call(ctx.with_next(Next::default()))).await;

    // A body that the method did not read goes away now.
    ctx.request.release_stream();

    if let Err(error) = called {
        fail(ctx, error).await;
    }
}

/// Run the middlewares and the method. An error or a panic becomes the answer of the
/// handler of errors, and a middleware that fails or answers stops the request.
async fn run(chain: Chain, ctx: &Context) {
    if chain.middlewares.is_empty() {
        return finish_chain(&chain.end, ctx).await;
    }

    run_from(Arc::new(chain), 0, ctx.clone()).await;
}

/// Run the middlewares and the method within the time of the route. A slower request
/// stops where it is waiting, and answers 503, unless it already answered.
async fn run_within(work: impl Future<Output = ()>, ctx: &Context, timeout: Option<Duration>) {
    let Some(timeout) = timeout else {
        return work.await;
    };

    let mut work = pin!(work);

    // Most methods answer without waiting for anything, and a timer costs more than them.
    if poll_fn(|context| Poll::Ready(work.as_mut().poll(context)))
        .await
        .is_ready()
    {
        return;
    }

    if tokio::time::timeout(timeout, work).await.is_err() && !ctx.response.sent() {
        fail(
            ctx,
            ServiceUnavailableException::new("The request took too long.").code("E_TIMEOUT"),
        )
        .await;
    }
}

/// Run the chain from a middleware on, in this task, so a scope opened around
/// `ctx.next()` covers the rest.
fn run_from(chain: Arc<Chain>, from: usize, ctx: Context) -> BoxFuture<'static, ()> {
    Box::pin(async move {
        for index in from..chain.middlewares.len() {
            if ctx.response.sent() {
                return;
            }

            let link = Arc::new(Link {
                chain: Arc::clone(&chain),
                after: index + 1,
                called: AtomicBool::new(false),
            });
            let middleware = Arc::clone(&chain.middlewares[index]);
            let each = ctx.with_next(Next(Some(Arc::clone(&link))));

            if let Err(error) = caught(middleware.call(each)).await {
                if link.called.load(Ordering::Acquire) {
                    // The rest answered already: the error takes its place.
                    ctx.response.reset_for_error();
                }

                fail(&ctx, error).await;

                return;
            }

            if link.called.swap(true, Ordering::AcqRel) {
                return;
            }
        }

        if !ctx.response.sent() {
            finish_chain(&chain.end, &ctx).await;
        }
    })
}

/// Run what comes after the middlewares, when none of them answered.
async fn finish_chain(end: &End, ctx: &Context) {
    match end {
        End::Method(endpoint) => run_method(&**endpoint, ctx).await,
        End::Missing(error) => fail(ctx, error.clone()).await,
        End::Static(file) => {
            if let Err(error) = caught(Box::pin(static_files::serve(
                &ctx.with_next(Next::default()),
                file,
            )))
            .await
            {
                fail(ctx, error).await;
            }
        }
        End::Nothing => {}
    }
}

/// Give an error of a stream that already began to the handler of errors, as any error,
/// so the log and what the project reports see it. The answer of the handler is dropped,
/// because the client already has a part of another one.
pub(crate) async fn report(ctx: Context, error: Exception) {
    let mut failed = error_context(ctx, error);

    failed.response = Response::new();

    if let Err(error) = caught(exception_handler::handle(failed)).await
        && !already_logged(&error)
    {
        Log::channel_or_vanilla("exception").error(error.to_log());
    }
}

/// Wait for a step, and turn its panic into an error, as a 500.
pub(crate) async fn caught<T>(step: impl Future<Output = Result<T>>) -> Result<T> {
    AssertUnwindSafe(step)
        .catch_unwind()
        .await
        .unwrap_or_else(|panic| Err(stopped(panic.as_ref())))
}

/// The error of a step that panicked.
pub(crate) fn stopped(panic: &(dyn Any + Send)) -> Exception {
    let message = panic
        .downcast_ref::<&str>()
        .map(ToString::to_string)
        .or_else(|| panic.downcast_ref::<String>().cloned());

    let error = match message {
        Some(message) => Exception::new(format!(
            "The request stopped: it panicked with message {message:?}."
        )),
        None => Exception::new("The request stopped: it panicked."),
    };

    error.code(PANIC)
}

/// The code of the error of a step that panicked.
pub(crate) const PANIC: &str = "E_PANIC";

/// Whether the error is a panic that a hook already wrote, as the one of
/// `#[athenna::main]`, so it is not written twice.
pub(crate) fn already_logged(error: &Exception) -> bool {
    error.code == PANIC && athenna_logger::__private::panics_logged()
}

/// Give the body to each interceptor, and keep what it gives back. An answer without a
/// value, as bytes or a file, passes untouched.
async fn intercept(interceptors: &[Arc<dyn AnyInterceptor>], ctx: &Context) -> Result<()> {
    for interceptor in interceptors {
        if !ctx.response.has_value() {
            return Ok(());
        }

        let interceptor = Arc::clone(interceptor);
        let each = ctx.clone();
        let value = tokio::spawn(
            Scope::Request(Arc::clone(&each.request.parts))
                .run(async move { interceptor.call(each).await })
                .in_current_span(),
        )
        .await
        .unwrap_or_else(|error| Err(panicked(&error)))?;

        ctx.response.replace_body(value);
    }

    Ok(())
}

/// What runs when the body of the answer ended: the terminators, then the log.
pub(crate) struct After {
    ctx: Context,
    terminators: Vec<Arc<dyn AnyTerminator>>,
    /// There is a terminator to run or a log to write.
    pending: bool,
    /// Tells a test that it finished.
    #[cfg(feature = "testing")]
    done: oneshot::Sender<()>,
}

impl After {
    /// Nothing when there is no terminator to run and no log to write.
    pub(crate) fn pending(self) -> Option<Self> {
        if self.pending {
            return Some(self);
        }

        #[cfg(feature = "testing")]
        let _ = self.done.send(());

        None
    }

    pub(crate) async fn run(self) {
        for terminator in &self.terminators {
            let terminator = Arc::clone(terminator);
            let each = self.ctx.clone();
            let ended = tokio::spawn(
                Scope::Request(Arc::clone(&each.request.parts))
                    .run(async move { terminator.call(each).await })
                    .in_current_span(),
            )
            .await
            .unwrap_or_else(|error| Err(panicked(&error)));

            if let Err(error) = ended
                && !already_logged(&error)
            {
                Log::channel_or_vanilla("exception").error(error.to_log());
            }
        }

        log(&self.ctx);

        #[cfg(feature = "testing")]
        let _ = self.done.send(());
    }
}

/// The channel of `http.logger`, unless it is off or the path of the request is ignored.
fn log_channel(config: &HttpConfig, ctx: &Context) -> Option<String> {
    let logger = &config.logger;
    let path = ctx.request.base_url();

    let is_ignored = || {
        logger
            .ignore_paths
            .iter()
            .any(|pattern| matches_pattern(pattern, path))
    };

    (logger.enabled && !is_ignored()).then(|| logger.channel.clone())
}

/// Write the request to the channel of `http.logger`.
fn log(ctx: &Context) {
    let Some(channel) = log_channel(&Config::get::<HttpConfig>(), ctx) else {
        return;
    };

    Log::channel_or_vanilla(&channel).info(entry(ctx));
}

/// Write the end of a connection that left HTTP: the same entry, as `WS`, with the code of
/// the close and how long it stayed open.
pub(crate) fn log_end(ctx: &Context, code: u16, duration: Duration) {
    let Some(channel) = log_channel(&Config::get::<HttpConfig>(), ctx) else {
        return;
    };

    Log::channel_or_vanilla(&channel).info(&RequestLog {
        method: "WS".to_string(),
        status: code,
        duration: duration.as_secs_f64() * 1000.0,
        ..entry(ctx)
    });
}

/// What the log says of a request.
fn entry(ctx: &Context) -> RequestLog {
    let request = &ctx.request;
    let parts = &request.parts;

    RequestLog {
        method: request.method().to_string(),
        url: request.original_host_url(),
        path: request.base_url().to_string(),
        status: ctx.response.status_code(),
        duration: ctx.response.response_time().as_secs_f64() * 1000.0,
        params: Value::clone(parts.params.json()),
        queries: Value::clone(parts.query()),
        headers: Value::clone(parts.headers.json()),
        body: Value::clone(parts.body()),
        response_headers: ctx.response.headers(),
        response_body: ctx.response.body(),
        data: ctx.data.to_json(),
    }
}

/// Tell if a path matches a pattern of `http.logger.ignore_paths`, where `*` is any text,
/// as `/health` or `/public/*`.
pub(crate) fn matches_pattern(pattern: &str, path: &str) -> bool {
    let mut pieces = pattern.split('*');
    let Some(first) = pieces.next() else {
        return pattern == path;
    };
    let Some(mut rest) = path.strip_prefix(first) else {
        return false;
    };
    let pieces: Vec<&str> = pieces.collect();

    let Some((last, middle)) = pieces.split_last() else {
        return rest.is_empty();
    };

    for piece in middle {
        match rest.find(piece) {
            Some(at) => rest = &rest[at + piece.len()..],
            None => return false,
        }
    }

    rest.len() >= last.len() && rest.ends_with(last)
}

/// Answer an error with the handler of errors, in the task of the request, so a scope
/// opened around `ctx.next()` covers it, and its panic is a 500. The headers written
/// before stay, as one of a middleware.
///
/// In a box, because few requests fail, and every one has room for its largest step.
fn fail(ctx: &Context, error: Exception) -> BoxFuture<'_, ()> {
    Box::pin(answer_error(ctx, error))
}

async fn answer_error(ctx: &Context, error: Exception) {
    // The body of a route with `.stream_body()` stopped, as a 413: the code that read it
    // may have failed with another error.
    let error = ctx.request.stopped_stream().unwrap_or(error);

    if !ctx.response.sent() {
        ctx.response.reset_for_error();
    }

    let handled = caught(exception_handler::handle(error_context(ctx.clone(), error))).await;

    if let Err(error) = handled {
        if !already_logged(&error) {
            Log::channel_or_vanilla("exception").error(error.to_log());
        }

        ctx.response.reset_for_error();
        ctx.response.status(500);

        if ctx.response.send(internal(500)).is_err() {
            ctx.response.reset();
        }
    }
}

fn panicked(error: &JoinError) -> Exception {
    let exception = Exception::new(format!("The request stopped: {error}."));

    match error.is_panic() {
        true => exception.code(PANIC),
        false => exception,
    }
}

/// A 500 with nothing of the error, when even the handler of errors failed.
fn plain_internal() -> http::Response<HttpBody> {
    let body = Full::new(Bytes::from(internal(500).to_string()))
        .map_err(|never| match never {})
        .boxed();
    let mut response = http::Response::new(body);

    *response.status_mut() = http::StatusCode::INTERNAL_SERVER_ERROR;
    response.headers_mut().insert(
        CONTENT_TYPE,
        http::HeaderValue::from_static("application/json; charset=utf-8"),
    );

    response
}

/// Tell if the body is a form with files, `multipart/form-data`.
fn is_multipart(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|essence| essence.trim().eq_ignore_ascii_case("multipart/form-data"))
}

/// The body as JSON: a JSON, a form or a text. An empty body is `{}`.
fn parse(headers: &HeaderMap, raw: &[u8]) -> Result<Value> {
    if raw.is_empty() {
        return Ok(Value::Object(serde_json::Map::new()));
    }

    let content_type = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let essence = content_type.split(';').next().unwrap_or_default().trim();
    // Almost every client writes it in lower case, so there is nothing to copy.
    let essence = if essence.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Cow::Owned(essence.to_ascii_lowercase())
    } else {
        Cow::Borrowed(essence)
    };

    if essence == "application/json" || essence.ends_with("+json") {
        return serde_json::from_slice(raw)
            .map_err(|_| BadRequestException::new("The body is not valid JSON."));
    }

    if essence == "application/x-www-form-urlencoded" {
        return Ok(fields(raw));
    }

    if essence.starts_with("text/") {
        return String::from_utf8(raw.to_vec())
            .map(Value::String)
            .map_err(|_| BadRequestException::new("The body is not valid UTF-8 text."));
    }

    let shown = if essence.is_empty() { "none" } else { &essence };

    Err(
        HttpException::new(format!("The content type `{shown}` is not supported."))
            .status(415)
            .code("E_UNSUPPORTED_MEDIA_TYPE"),
    )
}

/// The fields of a query or of a form, as `a=1&b=2&b=3&c[]=4&d[e]=5`:
/// `{ "a": "1", "b": ["2", "3"], "c": ["4"], "d": { "e": "5" } }`.
pub(crate) fn fields(raw: &[u8]) -> Value {
    let mut fields = body::Fields::default();

    for (name, value) in url::form_urlencoded::parse(raw) {
        fields.put(&name, Value::String(value.into_owned()));
    }

    fields.finish()
}

#[cfg(test)]
mod tests {
    use http::HeaderMap;
    use http::header::CONTENT_TYPE;
    use serde_json::json;

    use super::{fields, matches_pattern, parse};

    #[test]
    fn a_pattern_of_ignore_paths_takes_any_text_in_its_stars() {
        assert!(matches_pattern("*", "/orders"));
        assert!(matches_pattern("/health", "/health"));
        assert!(!matches_pattern("/health", "/health/db"));
        assert!(matches_pattern("/public/*", "/public/css/site.css"));
        assert!(!matches_pattern("/public/*", "/private/a"));
        assert!(matches_pattern("/api/*/status", "/api/v1/status"));
        assert!(!matches_pattern("/api/*/status", "/api/v1/statuses"));
        assert!(matches_pattern("*.css", "/a/b.css"));
    }

    fn typed(content_type: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();

        headers.insert(CONTENT_TYPE, content_type.parse().unwrap());
        headers
    }

    #[test]
    fn a_repeated_field_becomes_a_list() {
        assert_eq!(
            fields(b"a=1&b=2&b=3&b=4&c=a+b%21"),
            json!({ "a": "1", "b": ["2", "3", "4"], "c": "a b!" })
        );
    }

    #[test]
    fn a_field_with_brackets_is_nested_as_laravel_reads_it() {
        assert_eq!(
            fields(b"address[city]=Lima&address[street]=A&items[0][sku]=a&items[1][sku]=b"),
            json!({
                "address": { "city": "Lima", "street": "A" },
                "items": [{ "sku": "a" }, { "sku": "b" }],
            })
        );
        // The indexes make a list in their order, and `[]` a new item each time.
        assert_eq!(
            fields(b"items[1][sku]=b&items[0][sku]=a&rows[][n]=1&rows[][n]=2&a[b][]=1&a[b][]=2"),
            json!({
                "items": [{ "sku": "a" }, { "sku": "b" }],
                "rows": [{ "n": "1" }, { "n": "2" }],
                "a": { "b": ["1", "2"] },
            })
        );
        // Indexes with gaps are a list in their order, of any size, and a key with a 0 in
        // front, or a text among the indexes, an object.
        assert_eq!(
            fields(b"a[5]=x&a[]=y&a[2]=w&b[999999999]=z&c[01]=w&d[0]=1&d[e]=2"),
            json!({
                "a": ["w", "x", "y"],
                "b": ["z"],
                "c": { "01": "w" },
                "d": { "0": "1", "e": "2" },
            })
        );
    }

    #[test]
    fn a_name_repeated_many_times_costs_its_size() {
        for name in ["a", "a[b]"] {
            let raw = format!("{name}=&").repeat(200_000);
            let start = std::time::Instant::now();
            let read = fields(raw.as_bytes());
            let list = match name {
                "a" => &read["a"],
                _ => &read["a"]["b"],
            };

            assert_eq!(list.as_array().map(Vec::len), Some(200_000));
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "{name}"
            );
        }
    }

    #[test]
    fn the_names_that_conflict_or_break_follow_php() {
        assert_eq!(
            fields(b"a=1&a[b]=2&c[d]=2&c=1&e[f]=1&e[f]=2"),
            json!({ "a": { "b": "2" }, "c": "1", "e": { "f": ["1", "2"] } })
        );
        assert_eq!(
            fields(b"a[=1&[x]=2&b[c]d=3&e[f][g=4&h]=5"),
            json!({ "a[": "1", "[x]": "2", "b": { "c": "3" }, "e": { "f": "4" }, "h]": "5" })
        );

        let deep = |levels: usize| format!("a{}=1", "[b]".repeat(levels));

        assert!(fields(deep(64).as_bytes())["a"].is_object());
        assert_eq!(fields(deep(65).as_bytes()), json!({}));
    }

    #[test]
    fn a_field_with_brackets_is_always_a_list() {
        assert_eq!(
            fields(b"tags%5B%5D=a&ids[]=1&ids[]=2&ids=3&q[]"),
            json!({ "tags": ["a"], "ids": ["1", "2", "3"], "q": [""] })
        );
    }

    #[test]
    fn the_body_follows_its_content_type() {
        assert_eq!(parse(&HeaderMap::new(), b"").unwrap(), json!({}));
        assert_eq!(
            parse(&typed("application/json"), br#"{"a":1}"#).unwrap(),
            json!({ "a": 1 })
        );
        assert_eq!(
            parse(&typed("application/vnd.api+json; charset=utf-8"), b"[1]").unwrap(),
            json!([1])
        );
        assert_eq!(
            parse(&typed("application/x-www-form-urlencoded"), b"name=Ana").unwrap(),
            json!({ "name": "Ana" })
        );
        assert_eq!(
            parse(&typed("text/plain"), b"hello").unwrap(),
            json!("hello")
        );
        assert_eq!(
            parse(&typed("application/json"), b"{").unwrap_err().status,
            400
        );
        assert_eq!(
            parse(&typed("application/pdf"), b"%PDF")
                .unwrap_err()
                .status,
            415
        );
        assert_eq!(parse(&HeaderMap::new(), b"x").unwrap_err().status, 415);
    }
}
