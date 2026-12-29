//! How a request runs: its route, its body, its middlewares, its method, its interceptors,
//! the answer and its terminators.

use std::any::Any;
use std::error::Error;
use std::future::Future;
use std::net::SocketAddr;
use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};

use athenna_common::{Exception, Result, Value};
use athenna_config::Config;
use athenna_logger::{Log, RequestLog};
use bytes::Bytes;
use futures_util::FutureExt;
use http::header::{CONTENT_LENGTH, CONTENT_TYPE, HOST};
use http::{HeaderMap, Method};
use http_body_util::{BodyExt, Full, LengthLimitError, Limited};
use tokio::sync::oneshot;
use tokio::task::JoinError;
use tokio_util::task::TaskTracker;
use tracing::{Instrument, Span};

use crate::config::HttpConfig;
use crate::context::{Context, Data, Next, error_context};
use crate::exception_handler::{self, internal};
use crate::exceptions::{BadRequestException, HttpException, PayloadTooLargeException};
use crate::handler::Endpoint;
use crate::middleware::{AnyInterceptor, AnyMiddleware, AnyTerminator};
use crate::request::{Request, RequestParts, not_found};
use crate::response::{Guarded, HttpBody, Response, headers_to_json};
use crate::router::{self, Table, path::Miss};
use crate::schema::Untyped;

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
}

/// A request with its route and its body, ready to run.
struct Prepared {
    ctx: Context,
    table: Option<Arc<Table>>,
    route: Option<usize>,
    stage: Stage,
    only_head: bool,
}

/// Answer a request. It never fails: an error becomes the answer of the handler of
/// errors.
///
/// Everything after the body runs in a task of its own, so the method, its interceptors,
/// its terminators and its log finish even when the client goes away.
pub(crate) async fn dispatch<B>(
    request: http::Request<B>,
    connection: Connection,
) -> http::Response<HttpBody>
where
    B: http_body::Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    let (head, body) = request.into_parts();
    let id = uuid::Uuid::new_v4().to_string();
    let span = tracing::info_span!(
        "request",
        id = %id,
        method = %head.method,
        path = %head.uri.path(),
        route = tracing::field::Empty,
    );
    let prepared = prepare(head, body, connection, id, &span)
        .instrument(span.clone())
        .await;
    let (answer, answered) = oneshot::channel();

    tokio::spawn(pipeline(prepared, answer, span.clone()).instrument(span));

    answered.await.unwrap_or_else(|_| plain_internal())
}

/// Find the route and read the body.
async fn prepare<B>(
    head: http::request::Parts,
    body: B,
    connection: Connection,
    id: String,
    span: &Span,
) -> Prepared
where
    B: http_body::Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    let (max_param_length, body_limit) = {
        let config = Config::get::<HttpConfig>();

        (config.max_param_length, config.body_limit)
    };
    let only_head = head.method == Method::HEAD;
    let mut parts = RequestParts {
        id,
        method: head.method.clone(),
        uri: head.uri.clone(),
        version: head.version,
        host: host(&head, connection),
        secure: connection.secure,
        remote: connection.remote,
        local: connection.local,
        headers: headers_to_json(&head.headers),
        params: Value::Object(serde_json::Map::new()),
        query: fields(head.uri.query().unwrap_or_default().as_bytes()),
        body: Value::Object(serde_json::Map::new()),
        raw_body: Bytes::new(),
        route_name: None,
        route_url: head.uri.path().to_string(),
        validated: OnceLock::new(),
    };
    let original = head.uri.path_and_query().map_or("/", |path| path.as_str());
    let (table, route, stage) = match router::table() {
        Err(error) => (None, None, Stage::Failed(error)),
        Ok(table) => {
            let found = table.find(&head.method, head.uri.path()).map(|matched| {
                (
                    matched.index,
                    matched.params,
                    matched.longest,
                    matched.route.url.clone(),
                    matched.route.name.clone(),
                )
            });

            match found {
                Err(Miss::NotFound) => (
                    Some(table),
                    None,
                    Stage::NoRoute(not_found(&head.method, original)),
                ),
                Err(Miss::BadUrl) => (
                    Some(table),
                    None,
                    Stage::Failed(BadRequestException::new(format!(
                        "'{}' is not a valid url component",
                        head.uri.path()
                    ))),
                ),
                Ok((_, _, longest, _, _)) if longest > max_param_length => (
                    Some(table),
                    None,
                    Stage::Failed(
                        HttpException::new("The URL is too long.")
                            .status(414)
                            .code("E_URI_TOO_LONG"),
                    ),
                ),
                Ok((index, params, _, url, name)) => {
                    span.record("route", url.as_str());
                    parts.params = params;
                    parts.route_url = url;
                    parts.route_name = name;

                    let stage = match read(body, &head.headers, body_limit).await {
                        Ok(raw) => match parse(&head.headers, &raw) {
                            Ok(value) => {
                                parts.body = value;
                                parts.raw_body = raw;
                                Stage::Ready
                            }
                            Err(error) => Stage::Failed(error),
                        },
                        Err(error) => Stage::Failed(error),
                    };

                    (Some(table), Some(index), stage)
                }
            }
        }
    };
    let ctx = Context {
        request: Request {
            parts: Arc::new(parts),
            schema: Arc::new(Untyped),
        },
        response: Response::new(),
        data: Data::default(),
        next: Next::default(),
    };

    Prepared {
        ctx,
        table,
        route,
        stage,
        only_head,
    }
}

/// The middlewares, the method, the interceptors, and the answer, whose body runs the
/// terminators and the log when it ends.
async fn pipeline(
    prepared: Prepared,
    answer: oneshot::Sender<http::Response<HttpBody>>,
    span: Span,
) {
    let Prepared {
        ctx,
        table,
        route,
        stage,
        only_head,
    } = prepared;
    let globals = table.as_deref().map(|table| &table.globals);
    let compiled = table
        .as_deref()
        .and_then(|table| route.and_then(|index| table.route(index)));
    if let Some(route) = compiled {
        ctx.response.use_answers(route.answers.clone());
    }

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

    match stage {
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

            run(chain, &ctx).await;
        }
        Stage::NoRoute(error) => {
            let chain = Chain {
                middlewares: global_middlewares.to_vec(),
                end: End::Missing(error),
            };

            run(chain, &ctx).await;
        }
        Stage::Failed(error) => fail(&ctx, error).await,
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

    let response = match ctx.response.take(only_head) {
        Ok(response) => response,
        Err(problem) => {
            // The answer cannot be sent as it is, so the handler writes another one.
            ctx.response.reset();
            fail(&ctx, problem).await;

            ctx.response
                .take(only_head)
                .unwrap_or_else(|_| plain_internal())
        }
    };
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
    #[cfg(feature = "testing")]
    let (done, finished) = oneshot::channel();
    let ctx_response = ctx.response.clone();
    let after = After {
        ctx,
        terminators,
        #[cfg(feature = "testing")]
        done,
    };
    let (head, body) = response.into_parts();
    #[cfg(feature = "testing")]
    let head = {
        let mut head = head;

        head.extensions
            .insert(Finished(Arc::new(std::sync::Mutex::new(Some(finished)))));
        head
    };

    let response = ctx_response;
    let body = Guarded::new(body, response, span, Box::pin(after.run())).boxed();

    // When the client went away, the answer comes back and is dropped here, and its body
    // still runs the terminators.
    let _ = answer.send(http::Response::from_parts(head, body));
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

/// Run the middlewares and the method. An error or a panic becomes the answer of the
/// handler of errors, and a middleware that fails or answers stops the request.
async fn run(chain: Chain, ctx: &Context) {
    run_from(Arc::new(chain), 0, ctx.clone()).await;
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

        if ctx.response.sent() {
            return;
        }

        let method = ctx.with_next(Next::default());

        match &chain.end {
            End::Method(endpoint) => {
                if let Err(error) = caught(endpoint.call(method)).await {
                    fail(&ctx, error).await;
                }
            }
            End::Missing(error) => fail(&ctx, error.clone()).await,
            End::Nothing => {}
        }
    })
}

/// Wait for a step, and turn its panic into an error, as a 500.
async fn caught<T>(step: impl Future<Output = Result<T>>) -> Result<T> {
    AssertUnwindSafe(step)
        .catch_unwind()
        .await
        .unwrap_or_else(|panic| Err(stopped(panic.as_ref())))
}

/// The error of a step that panicked.
fn stopped(panic: &(dyn Any + Send)) -> Exception {
    let message = panic
        .downcast_ref::<&str>()
        .map(ToString::to_string)
        .or_else(|| panic.downcast_ref::<String>().cloned());

    match message {
        Some(message) => Exception::new(format!(
            "The request stopped: it panicked with message {message:?}."
        )),
        None => Exception::new("The request stopped: it panicked."),
    }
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
        let value = tokio::spawn(async move { interceptor.call(each).await }.in_current_span())
            .await
            .unwrap_or_else(|error| Err(panicked(&error)))?;

        ctx.response.replace_body(value);
    }

    Ok(())
}

/// What runs when the body of the answer ended: the terminators, then the log.
struct After {
    ctx: Context,
    terminators: Vec<Arc<dyn AnyTerminator>>,
    /// Tells a test that it finished.
    #[cfg(feature = "testing")]
    done: oneshot::Sender<()>,
}

impl After {
    async fn run(self) {
        for terminator in &self.terminators {
            let terminator = Arc::clone(terminator);
            let each = self.ctx.clone();
            let ended = tokio::spawn(async move { terminator.call(each).await }.in_current_span())
                .await
                .unwrap_or_else(|error| Err(panicked(&error)));

            if let Err(error) = ended {
                Log::channel_or_vanilla("exception").error(error.to_log());
            }
        }

        log(&self.ctx);

        #[cfg(feature = "testing")]
        let _ = self.done.send(());
    }
}

/// Write the request to the channel of `http.logger`, unless it is off or its path is
/// ignored.
fn log(ctx: &Context) {
    let channel = {
        let config = Config::get::<HttpConfig>();
        let logger = &config.logger;
        let path = ctx.request.base_url();

        if !logger.enabled
            || logger
                .ignore_paths
                .iter()
                .any(|pattern| matches_pattern(pattern, path))
        {
            return;
        }

        logger.channel.clone()
    };
    let request = &ctx.request;
    let parts = &request.parts;
    let entry = RequestLog {
        method: request.method().to_string(),
        url: request.original_host_url(),
        path: request.base_url().to_string(),
        status: ctx.response.status_code(),
        duration: ctx.response.response_time().as_secs_f64() * 1000.0,
        params: parts.params.clone(),
        queries: parts.query.clone(),
        headers: parts.headers.clone(),
        body: parts.body.clone(),
        response_headers: ctx.response.headers(),
        response_body: ctx.response.body(),
        data: ctx.data.to_json(),
    };

    Log::channel_or_vanilla(&channel).info(&entry);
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
async fn fail(ctx: &Context, error: Exception) {
    if !ctx.response.sent() {
        ctx.response.reset_for_error();
    }

    let handled = caught(exception_handler::handle(error_context(ctx.clone(), error))).await;

    if let Err(error) = handled {
        Log::channel_or_vanilla("exception").error(error.to_log());

        ctx.response.reset_for_error();
        ctx.response.status(500);

        if ctx.response.send(internal(500)).is_err() {
            ctx.response.reset();
        }
    }
}

fn panicked(error: &JoinError) -> Exception {
    Exception::new(format!("The request stopped: {error}."))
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

/// The host and the port of the request: the `Host` header, the authority of the URL in
/// HTTP/2, or the address of the server.
fn host(head: &http::request::Parts, connection: Connection) -> String {
    if let Some(host) = head.headers.get(HOST).and_then(|value| value.to_str().ok()) {
        return host.to_string();
    }

    if let Some(authority) = head.uri.authority() {
        return authority.to_string();
    }

    connection
        .local
        .map_or_else(|| "localhost".to_string(), |local| local.to_string())
}

/// Read the body, up to the limit.
async fn read<B>(body: B, headers: &HeaderMap, limit: usize) -> Result<Bytes>
where
    B: http_body::Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    let too_large =
        || PayloadTooLargeException::new(format!("The body is bigger than {limit} bytes."));
    let length = headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok());

    if length.is_some_and(|length| length > limit) {
        return Err(too_large());
    }

    match Limited::new(body, limit).collect().await {
        Ok(collected) => Ok(collected.to_bytes()),
        Err(error) if error.downcast_ref::<LengthLimitError>().is_some() => Err(too_large()),
        Err(_) => Err(BadRequestException::new("The body could not be read.")),
    }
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
    let essence = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();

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

    let shown = if essence.is_empty() {
        "none"
    } else {
        essence.as_str()
    };

    Err(
        HttpException::new(format!("The content type `{shown}` is not supported."))
            .status(415)
            .code("E_UNSUPPORTED_MEDIA_TYPE"),
    )
}

/// The fields of a query or of a form, as `a=1&b=2&b=3`: `{ "a": "1", "b": ["2", "3"] }`.
fn fields(raw: &[u8]) -> Value {
    let mut object = serde_json::Map::new();

    for (key, value) in url::form_urlencoded::parse(raw) {
        let value = Value::String(value.into_owned());

        match object.get_mut(key.as_ref()) {
            Some(Value::Array(values)) => values.push(value),
            Some(first) => {
                let first = first.take();

                object.insert(key.into_owned(), Value::Array(vec![first, value]));
            }
            None => {
                object.insert(key.into_owned(), value);
            }
        }
    }

    Value::Object(object)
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
