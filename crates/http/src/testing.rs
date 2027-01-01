//! Requests to the application in the tests, without a server.

use std::fmt::{self, Debug, Display, Formatter};
use std::future::{Future, IntoFuture};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use athenna_common::{Json, Value};
use bytes::Bytes;
use http::header::{COOKIE, HOST, SET_COOKIE};
use http::{HeaderMap, Method};
use http_body_util::{BodyExt, Full};
use serde::Serialize;
use tokio::io::DuplexStream;
use tokio::sync::oneshot;

use crate::dispatch::{Connection, Finished, dispatch};
use crate::response::headers_to_json;
use crate::router::Route;

/// Send requests to the routes of the application, in the same process, without a
/// server.
///
/// The headers of `authorize()` go in every request it sends.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// Route::post("/orders", async |ctx: Context| ctx.response.status(201).send(ctx.request.body()));
///
/// let request = TestRequest::new().authorize("Bearer my-token");
/// let response = request.post("/orders").body(json!({ "item": "book" })).await;
///
/// response
///     .assert_status_code(201)
///     .assert_body_contains(json!({ "item": "book" }));
/// # }
/// ```
#[derive(Debug, Clone, Default)]
pub struct TestRequest {
    headers: Vec<(String, String)>,
    jar: Jar,
}

/// The values of `.with_session()`, put in the session when it starts.
#[derive(Clone)]
pub(crate) struct SessionSeed(pub(crate) Value);

/// The values of the session after the request saved it.
#[derive(Clone)]
pub(crate) struct SessionSaved(pub(crate) Option<Value>);

/// The connection of a WebSocket, which the test gives after the answer 101.
#[derive(Clone)]
pub(crate) struct UpgradeSeed(Arc<Mutex<Option<oneshot::Receiver<DuplexStream>>>>);

impl UpgradeSeed {
    pub(crate) fn take(&self) -> Option<oneshot::Receiver<DuplexStream>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// How much waits in the connection of a test, as in the buffer of a real one.
const DUPLEX: usize = 64 * 1024;

/// Send a request that asks for another protocol, and give its connection after a 101.
#[doc(hidden)]
pub async fn open(mut request: PendingRequest) -> (TestResponse, Option<DuplexStream>) {
    let (give, connection) = oneshot::channel();

    request.upgrade = Some(UpgradeSeed(Arc::new(Mutex::new(Some(connection)))));

    let response = request.send_once().await;

    if response.status != 101 {
        return (response, None);
    }

    let (ours, theirs) = tokio::io::duplex(DUPLEX);

    (response, give.send(theirs).is_ok().then_some(ours))
}

/// The cookies that the answers gave, sent again as a browser does. The copies of a
/// [`TestRequest`] share them.
#[derive(Clone, Default)]
struct Jar(Arc<Mutex<Vec<Stored>>>);

/// A cookie of the jar, with its value as the server wrote it.
struct Stored {
    name: String,
    value: String,
    path: String,
    expires: Option<SystemTime>,
}

impl Debug for Jar {
    /// The names of the cookies, never their values.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_list()
            .entries(self.lock().iter().map(|cookie| cookie.name.clone()))
            .finish()
    }
}

impl Jar {
    fn lock(&self) -> MutexGuard<'_, Vec<Stored>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The header `Cookie` of a path, with the cookies that did not expire.
    fn header(&self, path: &str) -> Option<String> {
        let now = SystemTime::now();
        let mut cookies = self.lock();

        cookies.retain(|cookie| cookie.expires.is_none_or(|expires| expires > now));

        let pairs: Vec<String> = cookies
            .iter()
            .filter(|cookie| path_matches(&cookie.path, path))
            .map(|cookie| format!("{}={}", cookie.name, cookie.value))
            .collect();

        (!pairs.is_empty()).then(|| pairs.join("; "))
    }

    /// Keep the cookies of an answer, and drop the ones it deleted.
    fn keep(&self, headers: &HeaderMap, path: &str) {
        let mut cookies = self.lock();

        for header in headers.get_all(SET_COOKIE) {
            let Some(set) = header
                .to_str()
                .ok()
                .and_then(|header| SetCookie::parse(header, path))
            else {
                continue;
            };

            cookies.retain(|cookie| cookie.name != set.name || cookie.path != set.path);

            if !set.expired() {
                cookies.push(Stored {
                    name: set.name,
                    value: set.value,
                    path: set.path,
                    expires: set.expires,
                });
            }
        }
    }
}

/// A `Set-Cookie` of an answer, read.
struct SetCookie {
    name: String,
    value: String,
    path: String,
    expires: Option<SystemTime>,
}

impl SetCookie {
    /// Read a `Set-Cookie`. Without `Path`, the folder of the path of the request.
    fn parse(header: &str, request_path: &str) -> Option<Self> {
        let mut parts = header.split(';').map(str::trim);
        let (name, value) = parts.next()?.split_once('=')?;
        let mut path = None;
        let mut max_age = None;
        let mut expires = None;

        for part in parts {
            let (key, attribute) = part.split_once('=').unwrap_or((part, ""));

            if key.eq_ignore_ascii_case("path") && attribute.starts_with('/') {
                path = Some(attribute.to_string());
            } else if key.eq_ignore_ascii_case("max-age") {
                max_age = attribute.parse::<i64>().ok();
            } else if key.eq_ignore_ascii_case("expires") {
                expires = httpdate::parse_http_date(attribute).ok();
            }
        }

        let now = SystemTime::now();
        // `Max-Age` wins over `Expires`, as in a browser.
        let expires = match max_age {
            Some(seconds) if seconds <= 0 => Some(SystemTime::UNIX_EPOCH),
            Some(seconds) => now.checked_add(Duration::from_secs(seconds.unsigned_abs())),
            None => expires,
        };
        let path = path.unwrap_or_else(|| match request_path.rfind('/') {
            Some(0) | None => "/".to_string(),
            Some(end) => request_path[..end].to_string(),
        });

        Some(Self {
            name: name.trim().to_string(),
            value: value.trim().to_string(),
            path,
            expires,
        })
    }

    fn expired(&self) -> bool {
        self.expires
            .is_some_and(|expires| expires <= SystemTime::now())
    }
}

/// Tell if a cookie of a path goes with a request, as `/admin` with `/admin/users` and
/// never with `/administrator`.
fn path_matches(cookie: &str, path: &str) -> bool {
    path == cookie
        || path.starts_with(cookie)
            && (cookie.ends_with('/') || path[cookie.len()..].starts_with('/'))
}

impl TestRequest {
    /// A client without headers.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let request = TestRequest::new();
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Send this `Authorization` header in every request, as `Bearer my-token`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let request = TestRequest::new().authorize("Bearer my-token");
    /// ```
    pub fn authorize(mut self, token: impl Display) -> Self {
        self.headers
            .retain(|(name, _)| !name.eq_ignore_ascii_case("authorization"));
        self.headers
            .push(("authorization".to_string(), token.to_string()));
        self
    }

    /// Forget the cookies that the answers gave, as a browser that starts again. A copy of
    /// this client forgets them too.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/theme", async |ctx: Context| ctx.response.cookie(("theme", "dark")).send(()));
    /// Route::get("/theme", async |ctx: Context| {
    ///     ctx.response.send(json!({ "theme": ctx.request.cookie("theme") }))
    /// });
    ///
    /// let request = TestRequest::new();
    ///
    /// request.post("/theme").await;
    /// request.get("/theme").await.assert_body_deep_equal(json!({ "theme": "dark" }));
    ///
    /// request.clear_cookies();
    /// request.get("/theme").await.assert_body_deep_equal(json!({ "theme": null }));
    /// # }
    /// ```
    pub fn clear_cookies(&self) {
        self.jar.lock().clear();
    }

    /// A `GET` request. `.await` sends it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    ///
    /// TestRequest::new().get("/orders").await.assert_status_code(200);
    /// # }
    /// ```
    pub fn get(&self, url: &str) -> PendingRequest {
        self.request(Method::GET, url)
    }

    /// A `HEAD` request. `.await` sends it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    ///
    /// let response = TestRequest::new().head("/orders").await;
    ///
    /// response.assert_status_code(200);
    /// assert_eq!(response.text(), "");
    /// # }
    /// ```
    pub fn head(&self, url: &str) -> PendingRequest {
        self.request(Method::HEAD, url)
    }

    /// An `OPTIONS` request. `.await` sends it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::options("/orders", async |ctx: Context| ctx.response.status(204).send(()));
    ///
    /// TestRequest::new().options("/orders").await.assert_status_code(204);
    /// # }
    /// ```
    pub fn options(&self, url: &str) -> PendingRequest {
        self.request(Method::OPTIONS, url)
    }

    /// A `POST` request. `.await` sends it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::post("/orders", async |ctx: Context| ctx.response.status(201).send(ctx.request.body()));
    ///
    /// let response = TestRequest::new().post("/orders").body(json!({ "item": "book" })).await;
    ///
    /// response.assert_status_code(201);
    /// # }
    /// ```
    pub fn post(&self, url: &str) -> PendingRequest {
        self.request(Method::POST, url)
    }

    /// A `PUT` request. `.await` sends it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::put("/orders/:id", async |ctx: Context| ctx.response.send(ctx.request.body()));
    ///
    /// let response = TestRequest::new().put("/orders/7").body(json!({ "item": "pen" })).await;
    ///
    /// response.assert_body_deep_equal(json!({ "item": "pen" }));
    /// # }
    /// ```
    pub fn put(&self, url: &str) -> PendingRequest {
        self.request(Method::PUT, url)
    }

    /// A `PATCH` request. `.await` sends it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::patch("/orders/:id", async |ctx: Context| ctx.response.send(ctx.request.body()));
    ///
    /// let response = TestRequest::new().patch("/orders/7").body(json!({ "item": "pen" })).await;
    ///
    /// response.assert_status_code(200);
    /// # }
    /// ```
    pub fn patch(&self, url: &str) -> PendingRequest {
        self.request(Method::PATCH, url)
    }

    /// A `DELETE` request. `.await` sends it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::delete("/orders/:id", async |ctx: Context| ctx.response.status(204).send(()));
    ///
    /// TestRequest::new().delete("/orders/7").await.assert_status_code(204);
    /// # }
    /// ```
    pub fn delete(&self, url: &str) -> PendingRequest {
        self.request(Method::DELETE, url)
    }

    fn request(&self, method: Method, url: &str) -> PendingRequest {
        PendingRequest {
            method,
            url: url.to_string(),
            headers: self.headers.clone(),
            query: Vec::new(),
            body: None,
            form: Vec::new(),
            remote: IpAddr::V4(Ipv4Addr::LOCALHOST),
            cookies: Vec::new(),
            jar: self.jar.clone(),
            session: None,
            defaults: self.headers.clone(),
            from: None,
            follow: false,
            events: None,
            upgrade: None,
        }
    }
}

/// The most redirects that `.follow_redirects()` follows, as a browser.
const MAX_REDIRECTS: usize = 20;

/// A URL of the application with its protocol and host, as the browser of the tests sees
/// it: `/sign-up` is `http://localhost/sign-up`.
fn absolute(host: &str, url: &str) -> String {
    match url.starts_with('/') && !url.starts_with("//") {
        true => format!("http://{host}{url}"),
        false => url.to_string(),
    }
}

/// The path and the query of a URL of the application, or `None` for another site.
fn local(host: &str, url: &str) -> Option<String> {
    for scheme in ["http", "https"] {
        if let Some(rest) = url.strip_prefix(&format!("{scheme}://{host}")) {
            return match rest {
                "" => Some("/".to_string()),
                rest if rest.starts_with(['/', '?']) => Some(rest.to_string()),
                _ => None,
            };
        }
    }

    (url.starts_with('/') && !url.starts_with("//")).then(|| url.to_string())
}

/// A request of [`TestRequest`], before it is sent. `.await` sends it.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// Route::get("/orders", async |ctx: Context| ctx.response.send(ctx.request.queries()));
///
/// let response = TestRequest::new()
///     .get("/orders")
///     .query("page", 2)
///     .header("Accept-Language", "pt-BR")
///     .await;
///
/// response.assert_body_deep_equal(json!({ "page": "2" }));
/// # }
/// ```
#[must_use = "the request is only sent with `.await`"]
pub struct PendingRequest {
    method: Method,
    url: String,
    headers: Vec<(String, String)>,
    query: Vec<(String, String)>,
    body: Option<Bytes>,
    /// The fields and the files of a form, `multipart/form-data`.
    form: Vec<FormPart>,
    remote: IpAddr,
    /// The cookies of `.cookie()`, with their values as the server would write them.
    cookies: Vec<(String, String)>,
    jar: Jar,
    /// The values of `.with_session()`.
    session: Option<Value>,
    /// The headers of the [`TestRequest`], for the redirects that it follows.
    defaults: Vec<(String, String)>,
    /// The page of `.from()`.
    from: Option<String>,
    /// Follow the redirects of the application, from `.follow_redirects()`.
    follow: bool,
    /// How many server-sent events to read before leaving, from `.take_events()`.
    events: Option<usize>,
    /// The connection of a WebSocket.
    upgrade: Option<UpgradeSeed>,
}

/// A field or a file of the form of a [`PendingRequest`].
struct FormPart {
    name: String,
    /// The name of the file and its type, for a file.
    file: Option<(String, String)>,
    contents: Bytes,
}

impl Debug for PendingRequest {
    /// The method and the URL, never the headers or the body, which may have a secret.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PendingRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl PendingRequest {
    /// Send a header.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let request = TestRequest::new().get("/orders").header("Accept-Language", "pt-BR");
    /// ```
    pub fn header(mut self, name: &str, value: impl Display) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Send a cookie with its plain value: it is encrypted as the application encrypts it,
    /// unless its name is in `http.cookies.plain`. It goes over a cookie of the client
    /// with the same name.
    ///
    /// # Panics
    ///
    /// When the cookie cannot be encrypted, as without `APP_KEY`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::get("/", async |ctx: Context| {
    ///     ctx.response.send(json!({ "theme": ctx.request.cookie("theme") }))
    /// });
    ///
    /// let response = TestRequest::new().get("/").cookie("theme", "dark").await;
    ///
    /// response.assert_body_deep_equal(json!({ "theme": "dark" }));
    /// # }
    /// ```
    #[allow(
        clippy::panic,
        reason = "a test fails here, when its cookie cannot be encrypted"
    )]
    pub fn cookie(mut self, name: &str, value: impl Display) -> Self {
        match crate::cookie::encode(name, &value.to_string(), None) {
            Ok(encoded) => self.cookies.push((name.to_string(), encoded)),
            Err(error) => panic!("the cookie `{name}` cannot be sent: {}", error.message),
        }

        self
    }

    /// Send the request from a page of the application, as its `Referer`, so
    /// `redirect_back()` and a form that failed its validation go back to it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::post("/newsletter", async |ctx: Context| ctx.response.redirect_back());
    ///
    /// TestRequest::new()
    ///     .post("/newsletter")
    ///     .from("/blog")
    ///     .await
    ///     .assert_redirect_back();
    /// # }
    /// ```
    pub fn from(mut self, url: &str) -> Self {
        self.from = Some(url.to_string());
        self
    }

    /// Follow the redirects of the answer to pages of the application, with a `GET` and
    /// the cookies, as a browser does, up to the page they lead to. It stops at a redirect
    /// to another site, and gives it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::post("/orders", async |ctx: Context| ctx.response.redirect_to("/orders/7"));
    /// Route::get("/orders/:id", async |ctx: Context| ctx.response.send(json!({ "id": 7 })));
    ///
    /// TestRequest::new()
    ///     .post("/orders")
    ///     .follow_redirects()
    ///     .await
    ///     .assert_status_code(200)
    ///     .assert_body_deep_equal(json!({ "id": 7 }));
    /// # }
    /// ```
    pub fn follow_redirects(mut self) -> Self {
        self.follow = true;
        self
    }

    /// Read this many server-sent events of the answer and leave, as a page that closes
    /// its `EventSource`, for a stream that never ends. The answer has the events read,
    /// and the stream stops as when a client goes away.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/clock", async |ctx: Context| {
    ///     ctx.response
    ///         .event_stream(async |sender| {
    ///             for tick in 1.. {
    ///                 sender.send(json!({ "tick": tick })).await?;
    ///             }
    ///
    ///             Ok(())
    ///         })
    ///         .await
    /// });
    ///
    /// let response = TestRequest::new().get("/clock").take_events(2).await;
    ///
    /// assert_eq!(response.events()[1]["data"], json!({ "tick": 2 }));
    /// # }
    /// ```
    pub fn take_events(mut self, events: usize) -> Self {
        self.events = Some(events);
        self
    }

    /// Put values in the session before the method runs, on a route with the middleware
    /// `session`, with dots for a value inside another.
    ///
    /// # Panics
    ///
    /// When the values are not a JSON object.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/orders", async |ctx: Context| {
    ///     let coupon: Option<String> = ctx.session.pull("coupon")?;
    ///
    ///     ctx.response.send(json!({ "coupon": coupon }))
    /// })
    /// .middleware("session");
    ///
    /// TestRequest::new()
    ///     .post("/orders")
    ///     .with_session(json!({ "coupon": "WELCOME10" }))
    ///     .await
    ///     .assert_body_deep_equal(json!({ "coupon": "WELCOME10" }))
    ///     .assert_session_missing("coupon");
    /// # }
    /// ```
    #[allow(
        clippy::panic,
        reason = "a test fails here, when its session is not an object"
    )]
    pub fn with_session(mut self, values: impl Serialize) -> Self {
        match serde_json::to_value(values) {
            Ok(Value::Object(values)) => self.session = Some(Value::Object(values)),
            _ => panic!("the values of `with_session()` must be a JSON object"),
        }

        self
    }

    /// Add a value to the query of the URL, encoded.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let request = TestRequest::new().get("/orders").query("search", "Ana Lima");
    /// ```
    pub fn query(mut self, name: &str, value: impl Display) -> Self {
        self.query.push((name.to_string(), value.to_string()));
        self
    }

    /// Send a JSON body, with `Content-Type: application/json` unless `header()` chose
    /// another.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let request = TestRequest::new().post("/orders").body(json!({ "item": "book" }));
    /// ```
    pub fn body(mut self, body: impl Serialize) -> Self {
        let json = serde_json::to_vec(&body).unwrap_or_default();

        self.body = Some(Bytes::from(json));
        self.default_header("content-type", "application/json")
    }

    /// Send a body as it is, as a form or a text. Choose its `Content-Type` with
    /// `header()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let request = TestRequest::new()
    ///     .post("/login")
    ///     .header("Content-Type", "application/x-www-form-urlencoded")
    ///     .payload("email=ana%40example.com");
    /// ```
    pub fn payload(mut self, payload: impl Into<Bytes>) -> Self {
        self.body = Some(payload.into());
        self
    }

    /// Send a field of a form, `multipart/form-data`, as a browser does with a form that
    /// has a file. Without `.file()`, the form has only its fields.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let request = TestRequest::new()
    ///     .post("/avatars")
    ///     .field("name", "Ana Lima")
    ///     .file("avatar", "ana.png", vec![0x89, b'P', b'N', b'G']);
    /// ```
    pub fn field(mut self, name: &str, value: impl Display) -> Self {
        self.form.push(FormPart {
            name: name.to_string(),
            file: None,
            contents: Bytes::from(value.to_string()),
        });
        self
    }

    /// Send a file in a form, `multipart/form-data`, with the name it has in the computer
    /// of the client. Its `Content-Type` comes from the extension of the name, as a
    /// browser does. Send a field twice, or with `[]` in its name, for a list.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let request = TestRequest::new()
    ///     .post("/imports")
    ///     .file("contacts", "contacts.csv", "name,email\nAna,ana@example.com\n");
    /// ```
    pub fn file(mut self, name: &str, client_name: &str, contents: impl Into<Bytes>) -> Self {
        let content_type = mime_guess::from_path(client_name)
            .first_or_octet_stream()
            .to_string();

        self.form.push(FormPart {
            name: name.to_string(),
            file: Some((client_name.to_string(), content_type)),
            contents: contents.into(),
        });
        self
    }

    /// The body of the form, with the `Content-Type` of its boundary.
    fn encode_form(mut self) -> Self {
        if self.form.is_empty() {
            return self;
        }

        let boundary = format!("athenna-{}", uuid::Uuid::new_v4().simple());
        let quoted = |text: &str| {
            text.replace('"', "%22")
                .replace('\r', "%0D")
                .replace('\n', "%0A")
        };
        let mut body = Vec::new();

        for part in &self.form {
            body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
            body.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{}\"",
                    quoted(&part.name)
                )
                .as_bytes(),
            );

            if let Some((client_name, content_type)) = &part.file {
                body.extend_from_slice(
                    format!(
                        "; filename=\"{}\"\r\nContent-Type: {content_type}",
                        quoted(client_name)
                    )
                    .as_bytes(),
                );
            }

            body.extend_from_slice(b"\r\n\r\n");
            body.extend_from_slice(&part.contents);
            body.extend_from_slice(b"\r\n");
        }

        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        self.body = Some(Bytes::from(body));
        self.default_header(
            "content-type",
            &format!("multipart/form-data; boundary={boundary}"),
        )
    }

    /// Send the request from another address than `127.0.0.1`, as a client or a proxy of
    /// `http.trusted_proxies`.
    ///
    /// # Panics
    ///
    /// When the text is not an IP address, as a test that is written wrong.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/ip", async |ctx: Context| ctx.response.send(json!({ "ip": ctx.request.ip() })));
    ///
    /// let response = TestRequest::new().get("/ip").remote_address("203.0.113.7").await;
    ///
    /// response.assert_body_deep_equal(json!({ "ip": "203.0.113.7" }));
    /// # }
    /// ```
    #[allow(
        clippy::panic,
        reason = "a test fails here, when its address is written wrong"
    )]
    pub fn remote_address(mut self, address: &str) -> Self {
        match address.parse() {
            Ok(address) => self.remote = address,
            Err(_) => panic!("`{address}` is not an IP address"),
        }

        self
    }

    fn default_header(mut self, name: &str, value: &str) -> Self {
        if !self
            .headers
            .iter()
            .any(|(each, _)| each.eq_ignore_ascii_case(name))
        {
            self.headers.push((name.to_string(), value.to_string()));
        }

        self
    }

    #[allow(
        clippy::panic,
        reason = "a test fails here, with the mistakes of its routes or of its request"
    )]
    async fn send(mut self) -> TestResponse {
        let host = self
            .headers
            .iter()
            .rev()
            .find(|(name, _)| name.eq_ignore_ascii_case(HOST.as_str()))
            .map_or_else(|| "localhost".to_string(), |(_, value)| value.clone());
        let from = self.from.take().map(|url| absolute(&host, &url));

        if let Some(from) = &from {
            self.headers
                .retain(|(name, _)| !name.eq_ignore_ascii_case("referer"));
            self.headers.push(("Referer".to_string(), from.clone()));
        }

        let follow = self.follow;
        let jar = self.jar.clone();
        let defaults = self.defaults.clone();
        let remote = self.remote;
        let mut response = self.send_once().await;

        response.from = from;
        response.host.clone_from(&host);

        for _ in 0..MAX_REDIRECTS {
            if !follow || !(300..400).contains(&response.status) {
                break;
            }

            let Some(location) = response
                .header("location")
                .and_then(|url| local(&host, url))
            else {
                break;
            };
            let next = PendingRequest {
                method: Method::GET,
                url: location,
                headers: defaults.clone(),
                query: Vec::new(),
                body: None,
                form: Vec::new(),
                remote,
                cookies: Vec::new(),
                jar: jar.clone(),
                session: None,
                defaults: defaults.clone(),
                from: None,
                follow: false,
                events: None,
                upgrade: None,
            };
            let from = response.from.take();

            response = next.send_once().await;
            response.from = from;
            response.host.clone_from(&host);
        }

        response
    }

    #[allow(
        clippy::panic,
        reason = "a test fails here, with the mistakes of its routes or of its request"
    )]
    async fn send_once(self) -> TestResponse {
        if let Err(error) = Route::register() {
            panic!("{}", error.message);
        }

        let this = self.encode_form();
        let mut url = this.url;

        if !this.query.is_empty() {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(&this.query)
                .finish();
            let joiner = if url.contains('?') { '&' } else { '?' };

            url = format!("{url}{joiner}{query}");
        }

        let mut builder = http::Request::builder().method(this.method).uri(&url);
        let path = url.split(['?', '#']).next().unwrap_or("/").to_string();
        let mut cookies: Vec<String> = Vec::new();

        if let Some(kept) = this.jar.header(&path) {
            cookies.extend(
                crate::cookie::pairs(&kept)
                    .filter(|(name, _)| !this.cookies.iter().any(|(each, _)| each == name))
                    .map(|(name, value)| format!("{name}={value}")),
            );
        }

        cookies.extend(
            this.cookies
                .iter()
                .map(|(name, value)| format!("{name}={value}")),
        );

        for (name, value) in &this.headers {
            if name.eq_ignore_ascii_case(COOKIE.as_str()) {
                cookies.insert(0, value.clone());
            } else {
                builder = builder.header(name, value);
            }
        }

        if !cookies.is_empty() {
            builder = builder.header(COOKIE, cookies.join("; "));
        }

        // A request of the application itself, as one of its pages, so CSRF lets it in.
        let has_fetch_site = this
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("sec-fetch-site"));

        if !has_fetch_site {
            builder = builder.header("sec-fetch-site", "same-origin");
        }

        let has_host = this
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(HOST.as_str()));

        if !has_host {
            builder = builder.header(HOST, "localhost");
        }

        if let Some(session) = this.session {
            builder = builder.extension(SessionSeed(session));
        }

        if let Some(upgrade) = this.upgrade {
            builder = builder.extension(upgrade);
        }

        let request = match builder.body(Full::new(this.body.unwrap_or_default())) {
            Ok(request) => request,
            Err(error) => panic!("the test request to `{url}` is not valid: {error}"),
        };
        let connection = Connection {
            remote: Some(SocketAddr::from((this.remote, 0))),
            local: None,
            secure: false,
        };
        let response = dispatch(request, connection).await;
        let status = response.status().as_u16();
        let headers = response.headers().clone();

        this.jar.keep(&headers, &path);

        let finished = response.extensions().get::<Finished>().cloned();
        let session = response
            .extensions()
            .get::<SessionSaved>()
            .and_then(|saved| saved.0.clone());
        let body = read(response.into_body(), this.events).await;

        // The terminators and the log run after the body, so a test sees what they did.
        if let Some(finished) = finished {
            finished.wait().await;
        }

        TestResponse {
            status,
            headers,
            body,
            session,
            from: None,
            host: String::new(),
        }
    }
}

/// Read a body up to its end, up to the events asked for, or up to where it was cut, as
/// by an error in the middle of a stream: what arrived stays.
async fn read(mut body: crate::response::HttpBody, events: Option<usize>) -> Bytes {
    let mut read = Vec::new();

    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else {
            break;
        };

        if let Ok(data) = frame.into_data() {
            read.extend_from_slice(&data);

            if events
                .is_some_and(|wanted| sent_events(&String::from_utf8_lossy(&read)).len() >= wanted)
            {
                break;
            }
        }
    }

    Bytes::from(read)
}

/// The server-sent events of a text, as a browser reads them: each one with its `event`,
/// `message` without a name, its `data`, as JSON when it is JSON, and its `id`. A comment
/// and an event that did not end are skipped.
fn sent_events(text: &str) -> Vec<Value> {
    let text = text.replace("\r\n", "\n");
    let mut blocks: Vec<&str> = text.split("\n\n").collect();

    // The text after the last blank line is an event that did not end yet.
    blocks.pop();

    blocks
        .into_iter()
        .filter_map(|block| {
            let mut name = None;
            let mut id = None;
            let mut data: Vec<&str> = Vec::new();

            for line in block.lines().filter(|line| !line.starts_with(':')) {
                let (field, value) = line.split_once(':').unwrap_or((line, ""));
                let value = value.strip_prefix(' ').unwrap_or(value);

                match field {
                    "event" => name = Some(value),
                    "id" => id = Some(value),
                    "data" => data.push(value),
                    _ => {}
                }
            }

            if data.is_empty() {
                return None;
            }

            let data = data.join("\n");
            let data = serde_json::from_str::<Value>(&data).unwrap_or(Value::String(data));

            Some(serde_json::json!({
                "event": name.unwrap_or("message"),
                "data": data,
                "id": id,
            }))
        })
        .collect()
}

impl IntoFuture for PendingRequest {
    type Output = TestResponse;
    type IntoFuture = Pin<Box<dyn Future<Output = TestResponse> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.send())
    }
}

/// The answer to a [`TestRequest`], with its asserts. Each assert gives the answer back,
/// so they chain.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// Route::get("/orders/:id", async |ctx: Context| {
///     ctx.response.header("X-Total", 1).send(json!({ "id": ctx.request.param::<u64>("id")? }))
/// });
///
/// let response = TestRequest::new().get("/orders/7").await;
///
/// response
///     .assert_status_code(200)
///     .assert_body_contains_key("id")
///     .assert_header_contains(json!({ "x-total": "1" }));
///
/// assert_eq!(response.json()["id"], 7);
/// # }
/// ```
#[derive(Clone)]
pub struct TestResponse {
    status: u16,
    headers: HeaderMap,
    body: Bytes,
    /// The values of the session after the request saved it.
    session: Option<Value>,
    /// The page of `.from()`, with its protocol and host.
    from: Option<String>,
    /// The host of the request, as `localhost`.
    host: String,
}

impl Debug for TestResponse {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TestResponse")
            .field("status", &self.status)
            .field("body", &self.text())
            .finish_non_exhaustive()
    }
}

impl TestResponse {
    /// The status of the answer.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
    ///
    /// assert_eq!(TestRequest::new().get("/health").await.status(), 200);
    /// # }
    /// ```
    pub fn status(&self) -> u16 {
        self.status
    }

    /// The headers of the answer, as a JSON object with the names in lower case.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
    ///
    /// let headers = TestRequest::new().get("/health").await.headers();
    ///
    /// assert_eq!(headers["content-type"], "text/plain; charset=utf-8");
    /// # }
    /// ```
    pub fn headers(&self) -> Value {
        headers_to_json(&self.headers)
    }

    /// A header of the answer, without a difference of case in its name.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/old", async |ctx: Context| ctx.response.redirect_to("/new"));
    ///
    /// let response = TestRequest::new().get("/old").await;
    ///
    /// assert_eq!(response.header("Location"), Some("/new"));
    /// # }
    /// ```
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }

    /// The body as a text.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
    ///
    /// assert_eq!(TestRequest::new().get("/health").await.text(), "ok");
    /// # }
    /// ```
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The server-sent events of the answer, in order, each one with its `event`
    /// (`message` without a name), its `data`, as JSON when it is JSON, and its `id`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_http::sse::Event;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/progress", async |ctx: Context| {
    ///     ctx.response
    ///         .event_stream(async |sender| {
    ///             sender.send(json!({ "percent": 50 })).await?;
    ///             sender.send(Event::new("done", "ok").id("2")).await
    ///         })
    ///         .await
    /// });
    ///
    /// let events = TestRequest::new().get("/progress").await.events();
    ///
    /// assert_eq!(
    ///     events,
    ///     [
    ///         json!({ "event": "message", "data": { "percent": 50 }, "id": null }),
    ///         json!({ "event": "done", "data": "ok", "id": "2" }),
    ///     ]
    /// );
    /// # }
    /// ```
    pub fn events(&self) -> Vec<Value> {
        sent_events(&self.text())
    }

    /// The body as JSON, `null` when it is not JSON.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([{ "id": 1 }])));
    ///
    /// assert_eq!(TestRequest::new().get("/orders").await.json()[0]["id"], 1);
    /// # }
    /// ```
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The body as bytes, as of a file.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/report", async |ctx: Context| ctx.response.send_bytes(vec![1, 2], "application/octet-stream"));
    ///
    /// assert_eq!(TestRequest::new().get("/report").await.bytes(), [1, 2]);
    /// # }
    /// ```
    pub fn bytes(&self) -> &[u8] {
        &self.body
    }

    /// Fail the test unless the answer has this status.
    ///
    /// # Panics
    ///
    /// When the status is another, showing the body.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// TestRequest::new().get("/missing").await.assert_status_code(404);
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_status_code(&self, status: u16) -> &Self {
        assert!(
            self.status == status,
            "expected the status {status}, but it was {}\n  body: {}",
            self.status,
            self.text()
        );
        self
    }

    /// Fail the test when the answer has this status.
    ///
    /// # Panics
    ///
    /// When the status is this one.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// TestRequest::new().get("/missing").await.assert_is_not_status_code(200);
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_is_not_status_code(&self, status: u16) -> &Self {
        assert!(
            self.status != status,
            "expected another status than {status}\n  body: {}",
            self.text()
        );
        self
    }

    /// Fail the test unless the body has these fields and items, among others.
    ///
    /// # Panics
    ///
    /// When the body does not have them.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/user", async |ctx: Context| ctx.response.send(json!({ "name": "Ana", "roles": ["admin"] })));
    ///
    /// TestRequest::new().get("/user").await.assert_body_contains(json!({ "roles": ["admin"] }));
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_contains(&self, values: impl Serialize) -> &Self {
        let (body, values) = (self.json(), json(&values));

        assert!(
            contains(&body, &values),
            "the body does not contain the subset\n  body: {}\n  subset: {values}",
            self.text()
        );
        self
    }

    /// Fail the test when the body has these fields and items.
    ///
    /// # Panics
    ///
    /// When the body has them.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/user", async |ctx: Context| ctx.response.send(json!({ "name": "Ana" })));
    ///
    /// TestRequest::new().get("/user").await.assert_body_not_contains(json!({ "name": "Lima" }));
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_not_contains(&self, values: impl Serialize) -> &Self {
        let (body, values) = (self.json(), json(&values));

        assert!(
            !contains(&body, &values),
            "the body contains the subset\n  body: {}\n  subset: {values}",
            self.text()
        );
        self
    }

    /// Fail the test unless the body has a field, with dots for a field inside another, as
    /// `address.city`.
    ///
    /// # Panics
    ///
    /// When the body does not have it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/user", async |ctx: Context| ctx.response.send(json!({ "address": { "city": "Lima" } })));
    ///
    /// TestRequest::new().get("/user").await.assert_body_contains_key("address.city");
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_contains_key(&self, key: &str) -> &Self {
        assert!(
            Json::get(&self.json(), key).is_some(),
            "the body does not contain the key {key}\n  body: {}",
            self.text()
        );
        self
    }

    /// Fail the test when the body has a field.
    ///
    /// # Panics
    ///
    /// When the body has it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/user", async |ctx: Context| ctx.response.send(json!({ "name": "Ana" })));
    ///
    /// TestRequest::new().get("/user").await.assert_body_not_contains_key("password");
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_not_contains_key(&self, key: &str) -> &Self {
        assert!(
            Json::get(&self.json(), key).is_none(),
            "the body contains the key {key}\n  body: {}",
            self.text()
        );
        self
    }

    /// Fail the test unless the body has every one of these fields.
    ///
    /// # Panics
    ///
    /// When the body misses one.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/user", async |ctx: Context| ctx.response.send(json!({ "id": 1, "name": "Ana" })));
    ///
    /// TestRequest::new().get("/user").await.assert_body_contains_all_keys(["id", "name"]);
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_contains_all_keys<K: AsRef<str>>(
        &self,
        keys: impl IntoIterator<Item = K>,
    ) -> &Self {
        let body = self.json();
        let missing: Vec<String> = keys
            .into_iter()
            .filter(|key| Json::get(&body, key.as_ref()).is_none())
            .map(|key| key.as_ref().to_string())
            .collect();

        assert!(
            missing.is_empty(),
            "the body does not contain the keys {}\n  body: {}",
            missing.join(", "),
            self.text()
        );
        self
    }

    /// Fail the test when the body has any of these fields.
    ///
    /// # Panics
    ///
    /// When the body has one.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/user", async |ctx: Context| ctx.response.send(json!({ "name": "Ana" })));
    ///
    /// TestRequest::new().get("/user").await.assert_body_not_contains_all_keys(["password", "token"]);
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_not_contains_all_keys<K: AsRef<str>>(
        &self,
        keys: impl IntoIterator<Item = K>,
    ) -> &Self {
        let body = self.json();
        let found: Vec<String> = keys
            .into_iter()
            .filter(|key| Json::get(&body, key.as_ref()).is_some())
            .map(|key| key.as_ref().to_string())
            .collect();

        assert!(
            found.is_empty(),
            "the body contains the keys {}\n  body: {}",
            found.join(", "),
            self.text()
        );
        self
    }

    /// Fail the test unless the body is exactly this value.
    ///
    /// # Panics
    ///
    /// When the body is another.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/user", async |ctx: Context| ctx.response.send(json!({ "name": "Ana" })));
    ///
    /// TestRequest::new().get("/user").await.assert_body_deep_equal(json!({ "name": "Ana" }));
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_deep_equal(&self, value: impl Serialize) -> &Self {
        let value = json(&value);

        assert!(
            self.json() == value,
            "the body is not equal to the value\n  body: {}\n  value: {value}",
            self.text()
        );
        self
    }

    /// Fail the test when the body is exactly this value.
    ///
    /// # Panics
    ///
    /// When the body is this value.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/user", async |ctx: Context| ctx.response.send(json!({ "name": "Ana" })));
    ///
    /// TestRequest::new().get("/user").await.assert_body_not_deep_equal(json!({}));
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_not_deep_equal(&self, value: impl Serialize) -> &Self {
        let value = json(&value);

        assert!(
            self.json() != value,
            "the body is equal to the value\n  body: {}",
            self.text()
        );
        self
    }

    /// Fail the test unless the body is a JSON list.
    ///
    /// # Panics
    ///
    /// When it is not.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    ///
    /// TestRequest::new().get("/orders").await.assert_body_is_array();
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_is_array(&self) -> &Self {
        assert!(
            self.json().is_array(),
            "the body is not a list\n  body: {}",
            self.text()
        );
        self
    }

    /// Fail the test when the body is a JSON list.
    ///
    /// # Panics
    ///
    /// When it is.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/user", async |ctx: Context| ctx.response.send(json!({})));
    ///
    /// TestRequest::new().get("/user").await.assert_body_is_not_array();
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_is_not_array(&self) -> &Self {
        assert!(
            !self.json().is_array(),
            "the body is a list\n  body: {}",
            self.text()
        );
        self
    }

    /// Fail the test unless the body is a JSON object.
    ///
    /// # Panics
    ///
    /// When it is not.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/user", async |ctx: Context| ctx.response.send(json!({})));
    ///
    /// TestRequest::new().get("/user").await.assert_body_is_object();
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_is_object(&self) -> &Self {
        assert!(
            self.json().is_object(),
            "the body is not an object\n  body: {}",
            self.text()
        );
        self
    }

    /// Fail the test when the body is a JSON object.
    ///
    /// # Panics
    ///
    /// When it is.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    ///
    /// TestRequest::new().get("/orders").await.assert_body_is_not_object();
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_body_is_not_object(&self) -> &Self {
        assert!(
            !self.json().is_object(),
            "the body is an object\n  body: {}",
            self.text()
        );
        self
    }

    /// Fail the test unless the headers have these names and values, among others. The
    /// names are in lower case.
    ///
    /// # Panics
    ///
    /// When the headers do not have them.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.header("X-Total", 0).send(json!([])));
    ///
    /// TestRequest::new().get("/orders").await.assert_header_contains(json!({ "x-total": "0" }));
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_header_contains(&self, values: impl Serialize) -> &Self {
        let (headers, values) = (self.headers(), json(&values));

        assert!(
            contains(&headers, &values),
            "the headers do not contain the subset\n  headers: {headers}\n  subset: {values}"
        );
        self
    }

    /// Fail the test when the headers have these names and values.
    ///
    /// # Panics
    ///
    /// When the headers have them.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    ///
    /// TestRequest::new().get("/orders").await.assert_header_not_contains(json!({ "x-total": "0" }));
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_header_not_contains(&self, values: impl Serialize) -> &Self {
        let (headers, values) = (self.headers(), json(&values));

        assert!(
            !contains(&headers, &values),
            "the headers contain the subset\n  headers: {headers}\n  subset: {values}"
        );
        self
    }

    /// Fail the test unless the headers are exactly these.
    ///
    /// # Panics
    ///
    /// When the headers are others.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_config::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/total", async |ctx: Context| ctx.response.header("X-Total", 7).status(204).send(()));
    ///
    /// // Without the headers that every answer has.
    /// Config::set("http.helmet.enabled", false).unwrap();
    /// Config::set("http.rate_limit.enabled", false).unwrap();
    /// Config::set("http.request_id.echo", false).unwrap();
    ///
    /// TestRequest::new().get("/total").await.assert_header_deep_equal(json!({ "x-total": "7" }));
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_header_deep_equal(&self, values: impl Serialize) -> &Self {
        let (headers, values) = (self.headers(), json(&values));

        assert!(
            headers == values,
            "the headers are not equal to the value\n  headers: {headers}\n  value: {values}"
        );
        self
    }

    /// Fail the test when the headers are exactly these.
    ///
    /// # Panics
    ///
    /// When the headers are these.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    ///
    /// TestRequest::new().get("/orders").await.assert_header_not_deep_equal(json!({}));
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_header_not_deep_equal(&self, values: impl Serialize) -> &Self {
        let (headers, values) = (self.headers(), json(&values));

        assert!(
            headers != values,
            "the headers are equal to the value\n  headers: {headers}"
        );
        self
    }

    /// Fail the test unless the answer has a header, without a difference of case in its
    /// name.
    ///
    /// # Panics
    ///
    /// When it does not.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    ///
    /// TestRequest::new().get("/orders").await.assert_header_contains_key("Content-Type");
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_header_contains_key(&self, name: &str) -> &Self {
        assert!(
            self.headers.contains_key(name),
            "the headers do not contain {name}\n  headers: {}",
            self.headers()
        );
        self
    }

    /// Fail the test when the answer has a header.
    ///
    /// # Panics
    ///
    /// When it does.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    ///
    /// TestRequest::new().get("/orders").await.assert_header_not_contains_key("Set-Cookie");
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_header_not_contains_key(&self, name: &str) -> &Self {
        assert!(
            !self.headers.contains_key(name),
            "the headers contain {name}\n  headers: {}",
            self.headers()
        );
        self
    }

    /// Fail the test unless the answer has every one of these headers.
    ///
    /// # Panics
    ///
    /// When it misses one.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.header("X-Total", 0).send(json!([])));
    ///
    /// TestRequest::new().get("/orders").await.assert_header_contains_all_keys(["content-type", "x-total"]);
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_header_contains_all_keys<K: AsRef<str>>(
        &self,
        names: impl IntoIterator<Item = K>,
    ) -> &Self {
        let missing: Vec<String> = names
            .into_iter()
            .filter(|name| !self.headers.contains_key(name.as_ref()))
            .map(|name| name.as_ref().to_string())
            .collect();

        assert!(
            missing.is_empty(),
            "the headers do not contain {}\n  headers: {}",
            missing.join(", "),
            self.headers()
        );
        self
    }

    /// Fail the test when the answer has all of these headers.
    ///
    /// # Panics
    ///
    /// When it has every one.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    ///
    /// TestRequest::new().get("/orders").await.assert_header_not_contains_all_keys(["content-type", "x-total"]);
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_header_not_contains_all_keys<K: AsRef<str>>(
        &self,
        names: impl IntoIterator<Item = K>,
    ) -> &Self {
        let names: Vec<K> = names.into_iter().collect();
        let all = !names.is_empty()
            && names
                .iter()
                .all(|name| self.headers.contains_key(name.as_ref()));

        assert!(
            !all,
            "the headers contain all of the names\n  headers: {}",
            self.headers()
        );
        self
    }
}

#[track_caller]
fn json(value: &impl Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

impl TestResponse {
    /// The value of a cookie that the answer gave, decrypted. `None` when it gave none
    /// with the name, or deleted it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/theme", async |ctx: Context| ctx.response.cookie(("theme", "dark")).send(()));
    ///
    /// let response = TestRequest::new().post("/theme").await;
    ///
    /// assert_eq!(response.cookie("theme").as_deref(), Some("dark"));
    /// # }
    /// ```
    pub fn cookie(&self, name: &str) -> Option<String> {
        self.set_cookie(name)
            .filter(|set| !set.expired())
            .and_then(|set| crate::cookie::decode(name, &set.value))
    }

    /// The last `Set-Cookie` of a name.
    fn set_cookie(&self, name: &str) -> Option<SetCookie> {
        self.headers
            .get_all(SET_COOKIE)
            .iter()
            .filter_map(|header| header.to_str().ok())
            .filter_map(|header| SetCookie::parse(header, "/"))
            .rfind(|set| set.name == name)
    }

    /// Assert that the answer gave a cookie with this value, decrypted.
    ///
    /// # Panics
    ///
    /// When it gave none with the name, or another value.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/theme", async |ctx: Context| ctx.response.cookie(("theme", "dark")).send(()));
    ///
    /// TestRequest::new().post("/theme").await.assert_cookie("theme", "dark");
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_cookie(&self, name: &str, value: impl Display) -> &Self {
        let expected = value.to_string();

        match self.cookie(name) {
            Some(actual) if actual == expected => self,
            Some(actual) => {
                panic!("the cookie `{name}` is `{actual}`, not `{expected}`")
            }
            None => panic!("the answer gave no cookie `{name}` that can be read"),
        }
    }

    /// Assert that the answer told the browser to delete a cookie.
    ///
    /// # Panics
    ///
    /// When it did not delete the cookie.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::post("/tour/dismiss", async |ctx: Context| {
    ///     ctx.response.without_cookie("tour").send(())
    /// });
    ///
    /// TestRequest::new().post("/tour/dismiss").await.assert_cookie_expired("tour");
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_cookie_expired(&self, name: &str) -> &Self {
        if !self.set_cookie(name).is_some_and(|set| set.expired()) {
            panic!("the answer did not delete the cookie `{name}`");
        }

        self
    }

    /// Assert that the answer gave a cookie with the name, of any value.
    ///
    /// # Panics
    ///
    /// When it gave none, or deleted it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/theme", async |ctx: Context| ctx.response.cookie(("theme", "dark")).send(()));
    ///
    /// TestRequest::new().post("/theme").await.assert_cookie_present("theme");
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_cookie_present(&self, name: &str) -> &Self {
        if !self.set_cookie(name).is_some_and(|set| !set.expired()) {
            panic!("the answer gave no cookie `{name}`");
        }

        self
    }

    /// Assert that the answer did not give a cookie with the name.
    ///
    /// # Panics
    ///
    /// When it gave one.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/", async |ctx: Context| ctx.response.send(()));
    ///
    /// TestRequest::new().get("/").await.assert_cookie_missing("theme");
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_cookie_missing(&self, name: &str) -> &Self {
        if self.set_cookie(name).is_some() {
            panic!("the answer gave the cookie `{name}`");
        }

        self
    }
}

impl TestResponse {
    /// The value of the session after the request, with dots for a value inside another.
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    fn session_value(&self, key: &str) -> Option<&Value> {
        let Some(session) = &self.session else {
            panic!("the request had no session: give its route the middleware `session`");
        };

        Json::get(session, key)
    }

    /// Where the answer redirects, with only the path and the query for a page of the
    /// application, or `None` when it is not a redirect.
    fn redirect(&self) -> Option<String> {
        (300..400)
            .contains(&self.status)
            .then(|| self.header("location"))
            .flatten()
            .map(|location| local(&self.host, location).unwrap_or_else(|| location.to_string()))
    }

    /// Assert that the answer redirects to the URL, as `/dashboard`.
    ///
    /// # Panics
    ///
    /// When the answer is not a redirect, or goes elsewhere.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::post("/login", async |ctx: Context| ctx.response.redirect_to("/dashboard"));
    ///
    /// TestRequest::new().post("/login").await.assert_redirect_to("/dashboard");
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_redirect_to(&self, url: &str) -> &Self {
        let expected = local(&self.host, url).unwrap_or_else(|| url.to_string());

        match self.redirect() {
            Some(location) if location == expected => self,
            Some(location) => panic!("the answer redirects to {location}, not {expected}"),
            None => panic!("the answer is a {}, not a redirect", self.status),
        }
    }

    /// Assert that the answer redirects back to the page of `.from()`.
    ///
    /// # Panics
    ///
    /// When the request has no `.from()`, or the answer does not redirect to it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::post("/newsletter", async |ctx: Context| ctx.response.redirect_back());
    ///
    /// TestRequest::new()
    ///     .post("/newsletter")
    ///     .from("/blog")
    ///     .await
    ///     .assert_redirect_back();
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_redirect_back(&self) -> &Self {
        let Some(from) = &self.from else {
            panic!("give the request the page that it comes from, with `.from(\"/page\")`");
        };

        self.assert_redirect_to(from)
    }

    /// The errors of a form that failed its validation, flashed to the session.
    fn errors(&self) -> serde_json::Map<String, Value> {
        match self.session_value(crate::session::ERRORS) {
            Some(Value::Object(errors)) => errors.clone(),
            _ => serde_json::Map::new(),
        }
    }

    /// Assert that a form that failed its validation goes back to the page of `.from()`,
    /// with errors of these fields, among others.
    ///
    /// # Panics
    ///
    /// When it does not redirect back, or a field has no error.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_validator::prelude::*;
    ///
    /// #[derive(Debug, Validate)]
    /// struct SignUp {
    ///     #[validate(email)]
    ///     email: String,
    /// }
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/sign-up", async |ctx: Context| {
    ///     SignUp::validate(ctx.request.body().clone()).await?;
    ///
    ///     ctx.response.redirect_to("/dashboard")
    /// })
    /// .middleware("session");
    ///
    /// TestRequest::new()
    ///     .post("/sign-up")
    ///     .from("/sign-up")
    ///     .field("email", "ana")
    ///     .await
    ///     .assert_redirect_back_with_errors(&["email"])
    ///     .assert_session_has_input("email", "ana");
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_redirect_back_with_errors(&self, fields: &[&str]) -> &Self {
        self.assert_redirect_back();

        let errors = self.errors();

        for field in fields {
            if !errors.contains_key(*field) {
                panic!(
                    "the field `{field}` has no error; the errors are {}",
                    Value::Object(errors.clone())
                );
            }
        }

        self
    }

    /// Assert that the answer goes back to the page of `.from()`, without errors.
    ///
    /// # Panics
    ///
    /// When it does not redirect back, or the form has errors.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/newsletter", async |ctx: Context| ctx.response.redirect_back())
    ///     .middleware("session");
    ///
    /// TestRequest::new()
    ///     .post("/newsletter")
    ///     .from("/blog")
    ///     .await
    ///     .assert_redirect_back_without_errors();
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_redirect_back_without_errors(&self) -> &Self {
        self.assert_redirect_back();

        let errors = self.errors();

        if !errors.is_empty() {
            panic!("the form has errors: {}", Value::Object(errors));
        }

        self
    }

    /// Assert that what the user typed in a form that failed its validation goes back to
    /// it, flashed, with dots for a field inside another.
    ///
    /// # Panics
    ///
    /// When the request had no session, or the value is missing or another one.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/contact", async |_ctx: Context| -> Result<Response> {
    ///     Err(Exception::new("The name is missing.").status(422).code("E_VALIDATION_ERROR"))
    /// })
    /// .middleware("session");
    ///
    /// TestRequest::new()
    ///     .post("/contact")
    ///     .field("message", "Hello")
    ///     .await
    ///     .assert_session_has_input("message", "Hello");
    /// # }
    /// ```
    pub fn assert_session_has_input(&self, key: &str, value: impl Serialize) -> &Self {
        self.assert_session_has(&format!("{}.{key}", crate::session::OLD_INPUT), value)
    }

    /// Assert that a field of a form that failed its validation does not go back to it,
    /// as a password.
    ///
    /// # Panics
    ///
    /// When the request had no session, or the value was flashed.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/login", async |_ctx: Context| -> Result<Response> {
    ///     Err(Exception::new("The email is wrong.").status(422).code("E_VALIDATION_ERROR"))
    /// })
    /// .middleware("session");
    ///
    /// TestRequest::new()
    ///     .post("/login")
    ///     .field("email", "ana@example.com")
    ///     .field("password", "a secret")
    ///     .await
    ///     .assert_session_has_input("email", "ana@example.com")
    ///     .assert_session_missing_input("password");
    /// # }
    /// ```
    pub fn assert_session_missing_input(&self, key: &str) -> &Self {
        self.assert_session_missing(&format!("{}.{key}", crate::session::OLD_INPUT))
    }

    /// Assert that the session has a value after the request, flashed ones too.
    ///
    /// # Panics
    ///
    /// When the request had no session, or the value is missing or another one.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/orders", async |ctx: Context| {
    ///     ctx.session.flash("status", "Order placed!")?;
    ///
    ///     ctx.response.send(())
    /// })
    /// .middleware("session");
    ///
    /// TestRequest::new().post("/orders").await.assert_session_has("status", "Order placed!");
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_session_has(&self, key: &str, value: impl Serialize) -> &Self {
        let expected = serde_json::to_value(value).unwrap_or(Value::Null);

        match self.session_value(key) {
            Some(actual) if *actual == expected => self,
            Some(actual) => panic!("the session has `{key}` as {actual}, not {expected}"),
            None => panic!("the session has no `{key}`"),
        }
    }

    /// Assert that the session has a value after the request, of any value.
    ///
    /// # Panics
    ///
    /// When the request had no session, or the value is missing.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/cart", async |ctx: Context| {
    ///     ctx.session.put("cart", [7])?;
    ///
    ///     ctx.response.send(())
    /// })
    /// .middleware("session");
    ///
    /// TestRequest::new().post("/cart").await.assert_session_present("cart");
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_session_present(&self, key: &str) -> &Self {
        if self.session_value(key).is_none() {
            panic!("the session has no `{key}`");
        }

        self
    }

    /// Assert that the session does not have a value after the request.
    ///
    /// # Panics
    ///
    /// When the request had no session, or the value is there.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/logout", async |ctx: Context| {
    ///     ctx.session.invalidate()?;
    ///
    ///     ctx.response.send(())
    /// })
    /// .middleware("session");
    ///
    /// TestRequest::new()
    ///     .post("/logout")
    ///     .with_session(json!({ "user_id": 7 }))
    ///     .await
    ///     .assert_session_missing("user_id");
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_session_missing(&self, key: &str) -> &Self {
        if let Some(value) = self.session_value(key) {
            panic!("the session has `{key}` as {value}");
        }

        self
    }

    /// Assert that a value of the session, turned into the type, passes the check.
    ///
    /// # Panics
    ///
    /// When the request had no session, the value is missing, is not of the type, or does
    /// not pass.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// Route::post("/cart", async |ctx: Context| {
    ///     ctx.session.put("cart", [7, 9])?;
    ///
    ///     ctx.response.send(())
    /// })
    /// .middleware("session");
    ///
    /// TestRequest::new()
    ///     .post("/cart")
    ///     .await
    ///     .assert_session_where("cart", |cart: Vec<u64>| cart.contains(&7));
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test fails with a panic")]
    pub fn assert_session_where<T: serde::de::DeserializeOwned>(
        &self,
        key: &str,
        check: impl FnOnce(T) -> bool,
    ) -> &Self {
        let Some(value) = self.session_value(key) else {
            panic!("the session has no `{key}`");
        };
        let Ok(typed) = serde_json::from_value::<T>(value.clone()) else {
            panic!("the value `{key}` of the session is not of the type: {value}");
        };

        if !check(typed) {
            panic!("the value `{key}` of the session did not pass the check: {value}");
        }

        self
    }
}

/// Tell if a value has the fields and the items of the subset, among others.
fn contains(value: &Value, subset: &Value) -> bool {
    match (value, subset) {
        (Value::Object(value), Value::Object(subset)) => subset.iter().all(|(key, expected)| {
            value
                .get(key)
                .is_some_and(|actual| contains(actual, expected))
        }),
        (Value::Array(value), Value::Array(subset)) => subset
            .iter()
            .all(|expected| value.iter().any(|actual| contains(actual, expected))),
        (value, subset) => value == subset,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::contains;

    #[test]
    fn a_subset_follows_the_keys_and_the_items_in_any_order() {
        let value = json!({ "name": "Ana", "roles": ["admin", { "name": "staff", "level": 2 }] });

        assert!(contains(&value, &json!({ "name": "Ana" })));
        assert!(contains(
            &value,
            &json!({ "roles": [{ "name": "staff" }, "admin"] })
        ));
        assert!(!contains(&value, &json!({ "name": "Lima" })));
        assert!(!contains(&value, &json!({ "age": 1 })));
    }
}
