//! The response that a method fills.

use std::fmt::{self, Debug, Display, Formatter};
use std::future::{Future, IntoFuture};
use std::path::{Component, Path as StdPath, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use athenna_common::{Exception, Path, Result, Value};
use bytes::Bytes;
use futures_util::TryStreamExt;
use http::header::{
    CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG,
    LAST_MODIFIED, LOCATION, SET_COOKIE,
};
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use http_body::Frame;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, Full, StreamBody};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Serialize;
use tokio_util::io::ReaderStream;

use crate::answers::Answers;
use crate::exceptions::NotFoundException;

/// The body of the answer of the server.
pub(crate) type HttpBody = BoxBody<Bytes, std::io::Error>;

/// The response of a request: its status, its headers and its body.
///
/// The method answers with `ctx.response.send(value)`, which gives the `Result<Response>`
/// that it returns. Before it, `status()` and `header()` change the answer.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn store(ctx: Context) -> Result<Response> {
///     ctx.response
///         .status(201)
///         .header("Location", "/orders/7")
///         .send(json!({ "id": 7 }))
/// }
/// ```
#[derive(Clone)]
pub struct Response {
    state: Arc<Mutex<State>>,
    started: Instant,
}

struct State {
    status: StatusCode,
    status_set: bool,
    headers: HeaderMap,
    /// A header or a status that cannot be sent. The request fails with it.
    problem: Option<Exception>,
    body: Body,
    /// What `body()` gives: the value of `send()`.
    data: Value,
    sent: bool,
    /// The answer left for the client, so its headers are closed too.
    left: bool,
    /// How long the request took, once its body was sent.
    finished: Option<Duration>,
    /// The schemas of the answers of the route, that `send()` parses the body with.
    answers: Option<Arc<Answers>>,
}

pub(crate) enum Body {
    Empty,
    Full(Bytes),
    File(tokio::fs::File),
}

impl Debug for Response {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let state = self.lock();

        formatter
            .debug_struct("Response")
            .field("status", &state.status.as_u16())
            .field("sent", &state.sent)
            .finish_non_exhaustive()
    }
}

impl Response {
    pub(crate) fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                status: StatusCode::OK,
                status_set: false,
                headers: HeaderMap::new(),
                problem: None,
                body: Body::Empty,
                data: Value::Null,
                sent: false,
                left: false,
                finished: None,
                answers: None,
            })),
            started: Instant::now(),
        }
    }

    /// Tell if the answer was already given, by `send()` or another function that answers.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     if !ctx.response.sent() {
    ///         return ctx.response.send("ok");
    ///     }
    ///
    ///     Ok(ctx.response)
    /// }
    /// ```
    pub fn sent(&self) -> bool {
        self.lock().sent
    }

    /// The value given to `send()`, as JSON. `null` before it, and for a file.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     let response = ctx.response.send(json!({ "id": 7 }))?;
    ///
    ///     assert_eq!(response.body(), json!({ "id": 7 }));
    ///
    ///     Ok(response)
    /// }
    /// ```
    pub fn body(&self) -> Value {
        self.lock().data.clone()
    }

    /// The status of the answer, 200 unless `status()` changed it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn store(ctx: Context) -> Result<Response> {
    ///     ctx.response.status(201);
    ///
    ///     assert_eq!(ctx.response.status_code(), 201);
    ///
    ///     ctx.response.send(json!({ "id": 7 }))
    /// }
    /// ```
    pub fn status_code(&self) -> u16 {
        self.lock().status.as_u16()
    }

    /// The headers of the answer, as a JSON object with the names in lower case.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.header("X-Total", 42);
    ///
    ///     assert_eq!(ctx.response.headers()["x-total"], "42");
    ///
    ///     ctx.response.send(json!([]))
    /// }
    /// ```
    pub fn headers(&self) -> Value {
        headers_to_json(&self.lock().headers)
    }

    /// How long the request has taken so far.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     let took = ctx.response.response_time();
    ///
    ///     ctx.response.send(json!({ "took": took.as_millis() }))
    /// }
    /// ```
    pub fn response_time(&self) -> Duration {
        self.lock()
            .finished
            .unwrap_or_else(|| self.started.elapsed())
    }

    /// Choose the status of the answer. After the answer is given, it changes nothing, as
    /// `send()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn delete(ctx: Context) -> Result<Response> {
    ///     ctx.response.status(204).send(()) // `()` is an empty body
    /// }
    /// ```
    pub fn status(&self, code: u16) -> &Self {
        let mut state = self.lock();

        if state.sent {
            return self;
        }

        match StatusCode::from_u16(code) {
            Ok(status) => {
                state.status = status;
                state.status_set = true;
            }
            Err(_) => {
                state.problem = Some(Exception::new(format!("{code} is not a status of HTTP.")));
            }
        }

        drop(state);
        self
    }

    /// Write a header, replacing the one with the same name. `Set-Cookie` is added to the
    /// others instead.
    ///
    /// It works until the answer leaves for the client, even after `send()`: a middleware
    /// may write one after `ctx.next()`, and an interceptor too. A terminator runs after
    /// that, so there it changes nothing.
    ///
    /// A name or a value that cannot be a header, as one with a line break, makes the
    /// request fail with a 500, so a header never carries something else.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     ctx.response.header("X-Total", 42).header("Cache-Control", "no-store");
    ///
    ///     ctx.response.send(json!([]))
    /// }
    /// ```
    pub fn header(&self, name: &str, value: impl Display) -> &Self {
        let mut state = self.lock();

        if state.left {
            return self;
        }

        match header(name, &value.to_string()) {
            Ok((name, value)) if name == SET_COOKIE => {
                state.headers.append(name, value);
            }
            Ok((name, value)) => {
                state.headers.insert(name, value);
            }
            Err(problem) => state.problem = Some(problem),
        }

        drop(state);
        self
    }

    /// Write a header only when it is not written yet.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     ctx.response.header("Cache-Control", "no-store");
    ///     ctx.response.safe_header("Cache-Control", "max-age=60"); // keeps `no-store`
    ///
    ///     ctx.response.send(json!([]))
    /// }
    /// ```
    pub fn safe_header(&self, name: &str, value: impl Display) -> &Self {
        if !self.has_header(name) {
            self.header(name, value);
        }

        self
    }

    /// Remove a header.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     ctx.response.header("X-Debug", "on").remove_header("X-Debug");
    ///
    ///     ctx.response.send(json!([]))
    /// }
    /// ```
    pub fn remove_header(&self, name: &str) -> &Self {
        let mut state = self.lock();

        if !state.left {
            state.headers.remove(name);
        }

        drop(state);
        self
    }

    /// Tell if a header is written, without a difference of case in its name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     if !ctx.response.has_header("Cache-Control") {
    ///         ctx.response.header("Cache-Control", "no-store");
    ///     }
    ///
    ///     ctx.response.send(json!([]))
    /// }
    /// ```
    pub fn has_header(&self, name: &str) -> bool {
        self.lock().headers.contains_key(name)
    }

    /// Answer with a value: a JSON, or a text, `text/plain`, when the value is a text. `()`
    /// and `None` answer with an empty body.
    ///
    /// When the [`RouteSchema`](crate::RouteSchema) of the route has a type for the status,
    /// in `#[response(..)]`, the value passes through its schema: the fields that the type
    /// does not have stay out. A value that does not fit the schema is sent as it is.
    ///
    /// When the answer was already given, it keeps the first one.
    ///
    /// # Errors
    ///
    /// When the value cannot become JSON, as a map whose keys are not texts.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "id": 7, "name": "Ana" }))
    /// }
    ///
    /// async fn health(ctx: Context) -> Result<Response> {
    ///     ctx.response.send("ok")
    /// }
    /// ```
    pub fn send(&self, data: impl Serialize) -> Result<Response> {
        let data = self.parsed(serde_json::to_value(&data)?);
        let (body, content_type) = match &data {
            Value::Null => (Body::Empty, None),
            Value::String(text) => (
                Body::Full(Bytes::from(text.clone())),
                Some("text/plain; charset=utf-8"),
            ),
            other => (
                Body::Full(Bytes::from(other.to_string())),
                Some("application/json; charset=utf-8"),
            ),
        };

        Ok(self.answer(body, content_type, data))
    }

    /// Answer with bytes, as a PDF made in memory, with their content type.
    ///
    /// `send()` writes a list of bytes as a JSON list, so bytes come here.
    ///
    /// # Errors
    ///
    /// It never fails: the `Result` is what the method returns.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn report(ctx: Context) -> Result<Response> {
    ///     let pdf: Vec<u8> = b"%PDF-1.7".to_vec();
    ///
    ///     ctx.response.send_bytes(pdf, "application/pdf")
    /// }
    /// ```
    pub fn send_bytes(&self, bytes: impl Into<Bytes>, content_type: &str) -> Result<Response> {
        Ok(self.answer(Body::Full(bytes.into()), Some(content_type), Value::Null))
    }

    /// Answer with HTML, `text/html`.
    ///
    /// # Errors
    ///
    /// It never fails: the `Result` is what the method returns.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn home(ctx: Context) -> Result<Response> {
    ///     ctx.response.html("<h1>Hello, Ana!</h1>")
    /// }
    /// ```
    pub fn html(&self, html: impl Into<String>) -> Result<Response> {
        let html = html.into();

        Ok(self.answer(
            Body::Full(Bytes::from(html.clone())),
            Some("text/html; charset=utf-8"),
            Value::String(html),
        ))
    }

    /// Answer with a redirect to another URL: 302, or the status of `status()` when it is a
    /// redirect, as 301.
    ///
    /// # Errors
    ///
    /// It never fails here: a URL that cannot be a header makes the request answer 500.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn old(ctx: Context) -> Result<Response> {
    ///     ctx.response.status(301).redirect_to("/orders")
    /// }
    /// ```
    pub fn redirect_to(&self, url: &str) -> Result<Response> {
        {
            let mut state = self.lock();

            if !(state.status_set && state.status.is_redirection()) {
                state.status = StatusCode::FOUND;
            }
        }

        self.header(LOCATION.as_str(), url);

        Ok(self.answer(Body::Empty, None, Value::Null))
    }

    /// Answer with a file of `public/` (`Path::public()`), as it is read, without loading
    /// it whole. `.root(folder)` reads it from another folder.
    ///
    /// The path never leaves the folder: a path with `..` answers 404. An absolute path,
    /// without `.root()`, is used as it is.
    ///
    /// # Errors
    ///
    /// A 404 when the file does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn terms(ctx: Context) -> Result<Response> {
    ///     ctx.response.send_file("terms.pdf").await // `public/terms.pdf`
    /// }
    ///
    /// async fn report(ctx: Context) -> Result<Response> {
    ///     ctx.response.send_file("monthly.csv").root(Path::storage("reports")).await
    /// }
    /// ```
    pub fn send_file(&self, path: impl Into<PathBuf>) -> SendFile {
        SendFile {
            response: self.clone(),
            path: path.into(),
            root: None,
            download: None,
        }
    }

    /// Answer with a file to download, with the name that the browser saves it with.
    /// `.root(folder)` reads it from another folder than `public/`, as `send_file()`.
    ///
    /// # Errors
    ///
    /// A 404 when the file does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn invoice(ctx: Context) -> Result<Response> {
    ///     ctx.response
    ///         .download("invoices/7.pdf", "invoice.pdf")
    ///         .root(Path::storage(""))
    ///         .await
    /// }
    /// ```
    pub fn download(&self, path: impl Into<PathBuf>, name: impl Into<String>) -> SendFile {
        SendFile {
            response: self.clone(),
            path: path.into(),
            root: None,
            download: Some(name.into()),
        }
    }

    /// Answer with a template of `resources/views`, as HTML.
    ///
    /// # Errors
    ///
    /// When the template does not exist or fails.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn welcome(ctx: Context) -> Result<Response> {
    ///     ctx.response.view("welcome", json!({ "name": "Ana" })).await
    /// }
    /// ```
    #[cfg(feature = "view")]
    pub async fn view(&self, name: &str, data: impl Serialize) -> Result<Response> {
        let html = athenna_view::View::render(name, data).await?;

        self.html(html)
    }

    /// The value parsed by the schema of the answer of its status, or the value itself.
    fn parsed(&self, data: Value) -> Value {
        let (status, answers) = {
            let state = self.lock();

            match (&state.answers, state.sent) {
                (Some(answers), false) => (state.status.as_u16(), Arc::clone(answers)),
                _ => return data,
            }
        };

        answers.parse(status, &data).unwrap_or(data)
    }

    /// Parse the bodies of `send()` with the schemas of the answers of the route.
    pub(crate) fn use_answers(&self, answers: Option<Arc<Answers>>) {
        self.lock().answers = answers;
    }

    fn answer(&self, body: Body, content_type: Option<&str>, data: Value) -> Response {
        let mut state = self.lock();

        if state.sent {
            return self.clone();
        }

        if let Some(content_type) = content_type
            && !state.headers.contains_key(CONTENT_TYPE)
            && let Ok(value) = HeaderValue::from_str(content_type)
        {
            state.headers.insert(CONTENT_TYPE, value);
        }

        state.body = body;
        state.data = data;
        state.sent = true;
        drop(state);

        self.clone()
    }

    /// Forget the answer, before the handler of errors writes another one.
    pub(crate) fn reset(&self) {
        let mut state = self.lock();

        state.headers.clear();
        Self::clear(&mut state);
    }

    /// Forget the status and the body before the handler of errors answers, and keep the
    /// headers written before, as one of a middleware, except the ones of the old body.
    pub(crate) fn reset_for_error(&self) {
        let mut state = self.lock();

        for name in [
            CONTENT_TYPE,
            CONTENT_LENGTH,
            CONTENT_DISPOSITION,
            CONTENT_ENCODING,
            CONTENT_RANGE,
            ETAG,
            LAST_MODIFIED,
        ] {
            state.headers.remove(name);
        }

        Self::clear(&mut state);
    }

    fn clear(state: &mut State) {
        state.status = StatusCode::INTERNAL_SERVER_ERROR;
        state.status_set = false;
        state.problem = None;
        state.body = Body::Empty;
        state.data = Value::Null;
        state.sent = false;
    }

    /// Tell if the answer has a value, as JSON or a text, that an interceptor may change.
    /// An empty answer, bytes and a file pass the interceptors untouched.
    pub(crate) fn has_value(&self) -> bool {
        let state = self.lock();

        state.sent && !state.data.is_null() && matches!(state.body, Body::Full(_))
    }

    /// Put the value of an interceptor in the place of the body. A text keeps its type of
    /// content, and anything else becomes JSON.
    pub(crate) fn replace_body(&self, value: Value) {
        let mut state = self.lock();
        let json = HeaderValue::from_static("application/json; charset=utf-8");
        let is_json = state
            .headers
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.contains("json"));

        match &value {
            Value::Null => {
                state.headers.remove(CONTENT_TYPE);
                state.body = Body::Empty;
            }
            Value::String(text) => {
                if !state.headers.contains_key(CONTENT_TYPE) {
                    state.headers.insert(
                        CONTENT_TYPE,
                        HeaderValue::from_static("text/plain; charset=utf-8"),
                    );
                }

                state.body = Body::Full(Bytes::from(text.clone()));
            }
            other => {
                if !is_json {
                    state.headers.insert(CONTENT_TYPE, json);
                }

                state.body = Body::Full(Bytes::from(other.to_string()));
            }
        }

        state.headers.remove(CONTENT_LENGTH);
        state.data = value;
    }

    /// Keep how long the request took, when its body was sent.
    pub(crate) fn finish(&self) {
        let mut state = self.lock();

        if state.finished.is_none() {
            state.finished = Some(self.started.elapsed());
        }
    }

    /// The answer for the server.
    ///
    /// # Errors
    ///
    /// The problem of a header or of a status.
    pub(crate) fn take(&self, head: bool) -> Result<http::Response<HttpBody>> {
        let mut state = self.lock();

        if let Some(problem) = state.problem.take() {
            return Err(problem);
        }

        let body = std::mem::replace(&mut state.body, Body::Empty);

        // A `HEAD` answer says the size of the body of a `GET`, without sending it. A file
        // already says it.
        if head
            && let Body::Full(bytes) = &body
            && !state.headers.contains_key(CONTENT_LENGTH)
        {
            state
                .headers
                .insert(CONTENT_LENGTH, HeaderValue::from(bytes.len()));
        }

        let body = match body {
            _ if head => Empty::new().map_err(|never| match never {}).boxed(),
            Body::Empty => Empty::new().map_err(|never| match never {}).boxed(),
            Body::Full(bytes) => Full::new(bytes).map_err(|never| match never {}).boxed(),
            Body::File(file) => {
                BodyExt::boxed(StreamBody::new(ReaderStream::new(file).map_ok(Frame::data)))
            }
        };
        let mut response = http::Response::new(body);

        *response.status_mut() = state.status;
        *response.headers_mut() = state.headers.clone();
        state.left = true;

        Ok(response)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What runs when the body of an answer ended.
pub(crate) type AfterBody = Pin<Box<dyn Future<Output = ()> + Send>>;

/// The body of an answer, that runs the terminators and the log when it ends: sent
/// whole, failed, or dropped because the client went away.
pub(crate) struct Guarded {
    body: HttpBody,
    response: Response,
    span: tracing::Span,
    after: Mutex<Option<AfterBody>>,
}

impl Guarded {
    pub(crate) fn new(
        body: HttpBody,
        response: Response,
        span: tracing::Span,
        after: AfterBody,
    ) -> Self {
        Self {
            body,
            response,
            span,
            after: Mutex::new(Some(after)),
        }
    }

    /// Run what comes after the body, once.
    fn end(&self) {
        let after = self
            .after
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();

        let Some(after) = after else {
            return;
        };

        self.response.finish();

        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            crate::dispatch::AFTER.spawn_on(
                tracing::Instrument::instrument(after, self.span.clone()),
                &runtime,
            );
        }
    }
}

impl http_body::Body for Guarded {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<std::result::Result<Frame<Bytes>, std::io::Error>>> {
        let polled = Pin::new(&mut self.body).poll_frame(context);

        match &polled {
            std::task::Poll::Ready(None | Some(Err(_))) => self.end(),
            std::task::Poll::Ready(Some(Ok(_))) if self.body.is_end_stream() => self.end(),
            _ => {}
        }

        polled
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> http_body::SizeHint {
        self.body.size_hint()
    }
}

impl Drop for Guarded {
    fn drop(&mut self) {
        self.end();
    }
}

/// A file to answer with. `.await` answers.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn report(ctx: Context) -> Result<Response> {
///     ctx.response.send_file("monthly.csv").root(Path::storage("reports")).await
/// }
/// ```
#[must_use = "the file is only sent with `.await`"]
pub struct SendFile {
    response: Response,
    path: PathBuf,
    root: Option<PathBuf>,
    download: Option<String>,
}

impl Debug for SendFile {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SendFile")
            .field("path", &self.path)
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

impl SendFile {
    /// Read the file from this folder, instead of `public/`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn report(ctx: Context) -> Result<Response> {
    ///     ctx.response.send_file("monthly.csv").root(Path::storage("reports")).await
    /// }
    /// ```
    pub fn root(mut self, folder: impl Into<PathBuf>) -> Self {
        self.root = Some(folder.into());
        self
    }

    async fn run(self) -> Result<Response> {
        let not_found = || NotFoundException::new("The file was not found.");
        let path = resolve(self.root.as_deref(), &self.path).ok_or_else(not_found)?;
        let metadata = tokio::fs::metadata(&path).await.map_err(|_| not_found())?;

        if !metadata.is_file() {
            return Err(not_found());
        }

        let file = tokio::fs::File::open(&path)
            .await
            .map_err(|_| not_found())?;
        let mime = mime_guess::from_path(&path).first_or_octet_stream();
        let content_type = match mime.type_() {
            mime_guess::mime::TEXT => format!("{mime}; charset=utf-8"),
            _ => mime.to_string(),
        };
        let response = &self.response;

        response.safe_header(CONTENT_LENGTH.as_str(), metadata.len());

        if let Some(name) = &self.download {
            response.header(CONTENT_DISPOSITION.as_str(), disposition(name));
        }

        Ok(response.answer(Body::File(file), Some(&content_type), Value::Null))
    }
}

impl IntoFuture for SendFile {
    type Output = Result<Response>;
    type IntoFuture = Pin<Box<dyn Future<Output = Result<Response>> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.run())
    }
}

/// The path of a file inside its folder, or `None` when it would leave it.
fn resolve(root: Option<&StdPath>, path: &StdPath) -> Option<PathBuf> {
    if root.is_none() && path.is_absolute() {
        return Some(path.to_path_buf());
    }

    let inside = path
        .components()
        .all(|component| matches!(component, Component::Normal(_) | Component::CurDir));

    if !inside {
        return None;
    }

    Some(match root {
        Some(root) => root.join(path),
        None => Path::public(path),
    })
}

/// `attachment; filename="invoice.pdf"`, with the name escaped, and `filename*` for a name
/// that is not ASCII.
fn disposition(name: &str) -> String {
    const ENCODE: &AsciiSet = &NON_ALPHANUMERIC.remove(b'.').remove(b'-').remove(b'_');

    let plain: String = name
        .chars()
        .map(|char| match char {
            '"' | '\\' => '_',
            char if char.is_ascii() && !char.is_ascii_control() => char,
            _ => '_',
        })
        .collect();

    if plain == name {
        return format!("attachment; filename=\"{plain}\"");
    }

    format!(
        "attachment; filename=\"{plain}\"; filename*=UTF-8''{}",
        utf8_percent_encode(name, ENCODE)
    )
}

fn header(name: &str, value: &str) -> Result<(HeaderName, HeaderValue)> {
    let name = HeaderName::from_bytes(name.as_bytes())
        .map_err(|_| Exception::new(format!("`{name}` cannot be the name of a header.")))?;
    let value = HeaderValue::from_str(value)
        .map_err(|_| Exception::new(format!("The value of the header `{name}` is not valid.")))?;

    Ok((name, value))
}

/// The headers as a JSON object: the names in lower case, the values of a repeated name
/// joined by `, `, and `set-cookie` as a list.
pub(crate) fn headers_to_json(headers: &HeaderMap) -> Value {
    let mut json = serde_json::Map::new();

    for name in headers.keys() {
        let values: Vec<String> = headers
            .get_all(name)
            .iter()
            .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
            .collect();
        let value = match (name == SET_COOKIE, values.len()) {
            (true, _) => Value::from(values),
            (false, 1) => Value::from(values[0].clone()),
            (false, _) => Value::from(values.join(", ")),
        };

        json.insert(name.as_str().to_string(), value);
    }

    json.into()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{disposition, resolve};

    #[test]
    fn a_file_never_leaves_its_folder() {
        let root = Path::new("/srv/files");

        assert_eq!(
            resolve(Some(root), Path::new("a/b.txt")),
            Some(root.join("a/b.txt"))
        );
        assert_eq!(resolve(Some(root), Path::new("../secret")), None);
        assert_eq!(resolve(Some(root), Path::new("a/../../secret")), None);
        assert_eq!(resolve(Some(root), Path::new("/etc/passwd")), None);
        assert_eq!(
            resolve(None, Path::new("/srv/report.csv")),
            Some("/srv/report.csv".into())
        );
    }

    #[test]
    fn the_name_of_a_download_is_escaped() {
        assert_eq!(
            disposition("invoice.pdf"),
            "attachment; filename=\"invoice.pdf\""
        );
        assert_eq!(
            disposition("a\"b.pdf"),
            "attachment; filename=\"a_b.pdf\"; filename*=UTF-8''a%22b.pdf"
        );
        assert_eq!(
            disposition("relatório.pdf"),
            "attachment; filename=\"relat_rio.pdf\"; filename*=UTF-8''relat%C3%B3rio.pdf"
        );
    }
}
