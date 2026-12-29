//! Send HTTP requests.

mod body;
#[cfg(feature = "testing")]
mod fake;
mod response;
mod send;

use std::fmt::{self, Debug};
use std::future::{Future, IntoFuture};
use std::net::IpAddr;
use std::path::Path as StdPath;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, RwLock};
use std::time::Duration;

pub use body::{Body, FormData};
#[cfg(feature = "testing")]
pub(crate) use fake::restore as restore_fake;
#[cfg(feature = "testing")]
pub use fake::{FakeAnswer, FakeResponse, FakeSequence, HttpFake, IntoFakeAnswer};
use http::Method;
use indexmap::IndexMap;
pub use response::{ClientResponse, ClientStream, Timings};

use crate::error::CommonError;
use crate::file::File;
use crate::secret::Secret;

/// The builder that `HttpClient::builder()` copies. See [`HttpClient::set_builder`].
static DEFAULT: LazyLock<RwLock<HttpClientBuilder>> =
    LazyLock::new(|| RwLock::new(HttpClientBuilder::new()));

/// Send HTTP requests. Use [`HttpClient::builder`] to set headers, a body, a timeout and
/// the other options first.
///
/// A status that is not a success is an error, [`CommonError::HttpStatus`], unless the
/// builder has `.throw_http_errors(false)`. A success is a 2xx or a 304, and also a 3xx when
/// the redirects are off. A `GET`, `PUT`, `HEAD`, `DELETE`, `OPTIONS` or `TRACE` that fails
/// by the network or with a status such as 503 is tried 2 more times.
///
/// # Examples
///
/// ```no_run
/// # use athenna_common::prelude::*;
/// # use athenna_common::{CommonError, HttpClient};
/// # #[derive(serde::Deserialize)]
/// # struct User { name: String }
/// # async fn run() -> Result<(), CommonError> {
/// let user: User = HttpClient::get("https://api.example.com/users/1").await?.json()?;
///
/// let response = HttpClient::builder()
///     .prefix_url("https://api.example.com")
///     .header("authorization", "Bearer token")
///     .body(json!({ "name": "Ana" }))
///     .post("/users")
///     .await?;
/// # Ok(())
/// # }
/// ```
pub struct HttpClient;

impl HttpClient {
    /// Change the builder that [`HttpClient::builder`] and the other methods start from,
    /// as to send a header in every request.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{HttpClient, HttpClientBuilder};
    /// HttpClient::set_builder(HttpClientBuilder::new().header("user-agent", "my-app"));
    /// ```
    pub fn set_builder(builder: HttpClientBuilder) {
        let mut default = DEFAULT
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        *default = builder;
    }

    /// A builder with the options of [`HttpClient::set_builder`]. Use
    /// [`HttpClientBuilder::new`] for one without them.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClient::builder()
    ///     .header("authorization", "Bearer token")
    ///     .get("https://api.example.com/users")
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn builder() -> HttpClientBuilder {
        DEFAULT
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Download a file to a path, and return it. See [`HttpClientBuilder::download`]. With
    /// options, write them after [`HttpClient::get`]:
    /// `HttpClient::get(url).timeout(..).download(path)`.
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached,
    /// [`CommonError::HttpStatus`] for a status that is not a success, and [`CommonError::Io`]
    /// when the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let file =
    ///     HttpClient::download("https://example.com/report.pdf", Path::storage("report.pdf"))
    ///         .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn download(
        url: impl Into<String>,
        path: impl AsRef<StdPath>,
    ) -> Result<File, CommonError> {
        Self::builder().url(url).download(path).await
    }

    /// Send a `GET`. Its options come after it, as `.header()`, `.query()` and `.body()`, and
    /// `.await` sends it: it is a [`HttpClientBuilder`] with the options of
    /// [`HttpClient::set_builder`].
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClient::get("https://api.example.com/users").query("page", 2).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn get(url: impl Into<String>) -> HttpClientBuilder {
        Self::builder().method(Method::GET).url(url)
    }

    /// Send a `POST`. Its options come after it, as `.header()`, `.query()` and `.body()`, and
    /// `.await` sends it: it is a [`HttpClientBuilder`] with the options of
    /// [`HttpClient::set_builder`].
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # use serde_json::json;
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClient::post("https://api.example.com/users")
    ///     .body(json!({ "name": "Ana" }))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn post(url: impl Into<String>) -> HttpClientBuilder {
        Self::builder().method(Method::POST).url(url)
    }

    /// Send a `PUT`. Its options come after it, as `.header()`, `.query()` and `.body()`, and
    /// `.await` sends it: it is a [`HttpClientBuilder`] with the options of
    /// [`HttpClient::set_builder`].
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClient::put("https://api.example.com/users/1/active").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn put(url: impl Into<String>) -> HttpClientBuilder {
        Self::builder().method(Method::PUT).url(url)
    }

    /// Send a `PATCH`. Its options come after it, as `.header()`, `.query()` and `.body()`, and
    /// `.await` sends it: it is a [`HttpClientBuilder`] with the options of
    /// [`HttpClient::set_builder`].
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # use serde_json::json;
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClient::patch("https://api.example.com/users/1")
    ///     .body(json!({ "name": "Ana" }))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn patch(url: impl Into<String>) -> HttpClientBuilder {
        Self::builder().method(Method::PATCH).url(url)
    }

    /// Send a `DELETE`. Its options come after it, as `.header()`, `.query()` and `.body()`, and
    /// `.await` sends it: it is a [`HttpClientBuilder`] with the options of
    /// [`HttpClient::set_builder`].
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClient::delete("https://api.example.com/users/1").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn delete(url: impl Into<String>) -> HttpClientBuilder {
        Self::builder().method(Method::DELETE).url(url)
    }

    /// Send a `HEAD`, which receives only the status and the headers. Its options come after it, as `.header()`, `.query()` and `.body()`, and
    /// `.await` sends it: it is a [`HttpClientBuilder`] with the options of
    /// [`HttpClient::set_builder`].
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let exists = HttpClient::head("https://example.com/logo.png").await?.ok;
    /// # Ok(())
    /// # }
    /// ```
    pub fn head(url: impl Into<String>) -> HttpClientBuilder {
        Self::builder().method(Method::HEAD).url(url)
    }
}

/// The request that [`HttpClientBuilder::before_request`] receives, and may change.
///
/// # Examples
///
/// ```
/// # use athenna_common::HttpClientBuilder;
/// let builder = HttpClientBuilder::new().before_request(|request| {
///     println!("{} {}", request.method, request.url);
/// });
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ClientRequest {
    /// The method, such as `GET`.
    pub method: Method,
    /// The whole URL, with the query.
    pub url: String,
    /// The headers, with their names in lowercase.
    pub headers: IndexMap<String, String>,
    /// What the request sends.
    pub body: Option<Body>,
}

/// What [`HttpClientBuilder::retry_strategy`] receives to choose the time until the
/// next try.
///
/// # Examples
///
/// ```
/// # use athenna_common::prelude::*;
/// # use athenna_common::HttpClientBuilder;
/// let builder = HttpClientBuilder::new().retry_strategy(|_, _, retry| retry.computed_delay * 2);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryObject {
    /// The time that the default rules chose: the one of `retry-after`, or 1 second
    /// doubled at each try, plus up to 100 milliseconds at random. Zero when they would
    /// not try again.
    pub computed_delay: Duration,
    /// The time that the server asked for, in the header `retry-after`.
    pub retry_after: Option<Duration>,
}

/// Keeps the cookies that servers send, and sends them back, as a browser does. Give the
/// same jar to many builders to share them.
///
/// # Examples
///
/// ```
/// # use athenna_common::{CookieJar, HttpClientBuilder};
/// let jar = CookieJar::new();
/// let builder = HttpClientBuilder::new().cookie_jar(jar.clone());
/// ```
#[derive(Clone, Default)]
pub struct CookieJar(Arc<reqwest::cookie::Jar>);

impl CookieJar {
    /// An empty jar.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::CookieJar;
    /// let jar = CookieJar::new();
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a cookie, as a server would send it, for a URL.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::CookieJar;
    /// let jar = CookieJar::new();
    ///
    /// jar.add("session=abc; Path=/", "https://example.com");
    ///
    /// assert_eq!(jar.cookies("https://example.com").as_deref(), Some("session=abc"));
    /// ```
    pub fn add(&self, cookie: &str, url: &str) {
        if let Ok(url) = reqwest::Url::parse(url) {
            self.0.add_cookie_str(cookie, &url);
        }
    }

    /// The cookies that a request to the URL sends, as the header `cookie`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::CookieJar;
    /// assert_eq!(CookieJar::new().cookies("https://example.com"), None);
    /// ```
    pub fn cookies(&self, url: &str) -> Option<String> {
        use reqwest::cookie::CookieStore;

        let url = reqwest::Url::parse(url).ok()?;
        let cookies = self.0.cookies(&url)?;

        cookies.to_str().ok().map(String::from)
    }
}

impl PartialEq for CookieJar {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Debug for CookieJar {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CookieJar")
    }
}

/// The options of TLS, for servers with their own certificates: the methods
/// [`HttpClientBuilder::reject_unauthorized`], [`HttpClientBuilder::certificate_authority`],
/// [`HttpClientBuilder::certificate`] and [`HttpClientBuilder::key`] fill them.
#[derive(Debug, Clone)]
pub(crate) struct HttpsOptions {
    pub(crate) reject_unauthorized: bool,
    pub(crate) certificate_authority: Option<Vec<u8>>,
    pub(crate) certificate: Option<Vec<u8>>,
    pub(crate) key: Option<Secret<Vec<u8>>>,
}

impl PartialEq for HttpsOptions {
    fn eq(&self, other: &Self) -> bool {
        let same_key = match (&self.key, &other.key) {
            (Some(key), Some(other)) => key.expose() == other.expose(),
            (None, None) => true,
            _ => false,
        };

        self.reject_unauthorized == other.reject_unauthorized
            && self.certificate_authority == other.certificate_authority
            && self.certificate == other.certificate
            && same_key
    }
}

impl Default for HttpsOptions {
    fn default() -> Self {
        Self {
            reject_unauthorized: true,
            certificate_authority: None,
            certificate: None,
            key: None,
        }
    }
}

type BeforeRequest = Arc<dyn Fn(&mut ClientRequest) + Send + Sync>;
type BeforeRedirect = Arc<dyn Fn(&mut ClientRequest, &ClientResponse) + Send + Sync>;
type BeforeRetry = Arc<dyn Fn(&CommonError, u32) + Send + Sync>;
type BeforeError = Arc<dyn Fn(CommonError) -> CommonError + Send + Sync>;
type AfterResponse = Arc<dyn Fn(&ClientResponse) + Send + Sync>;
type RetryStrategy = Arc<dyn Fn(&CommonError, u32, &RetryObject) -> Duration + Send + Sync>;

#[derive(Clone, Default)]
struct Hooks {
    before_request: Vec<BeforeRequest>,
    before_redirect: Vec<BeforeRedirect>,
    before_retry: Vec<BeforeRetry>,
    before_error: Vec<BeforeError>,
    after_response: Vec<AfterResponse>,
}

/// The options that need their own pool of connections. Requests with the same ones
/// share a pool.
#[derive(Debug, Clone, PartialEq)]
struct ClientOptions {
    connect_timeout: Duration,
    read_timeout: Option<Duration>,
    decompress: bool,
    http2: bool,
    local_address: Option<IpAddr>,
    cookie_jar: Option<CookieJar>,
    https: Option<HttpsOptions>,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(30),
            read_timeout: None,
            decompress: true,
            http2: false,
            local_address: None,
            cookie_jar: None,
            https: None,
        }
    }
}

/// The options of a request, set one by one, and sent by `get()`, `post()` and the
/// other methods. Clone it to send many requests with the same options.
///
/// It starts with 30 seconds to connect, 30 seconds without receiving data when there is
/// no [`timeout`](Self::timeout), at most 10 redirects, and 2 more tries.
/// The requests send `accept: application/json`, unless another `accept` is set. Only
/// [`stream`](Self::stream) and [`download`](Self::download) send `accept: */*` instead.
///
/// # Examples
///
/// ```no_run
/// # use athenna_common::prelude::*;
/// # use athenna_common::{CommonError, HttpClientBuilder};
/// # async fn run() -> Result<(), CommonError> {
/// let api = HttpClientBuilder::new()
///     .prefix_url("https://api.example.com")
///     .header("authorization", "Bearer token")
///     .throw_http_errors(false);
///
/// let users = api.clone().get("/users").await?;
/// let created = api.body(json!({ "name": "Ana" })).post("/users").await?;
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct HttpClientBuilder {
    method: Method,
    prefix_url: Option<String>,
    url: Option<String>,
    headers: IndexMap<String, String>,
    query: IndexMap<String, String>,
    body: Option<Body>,
    timeout: Option<Duration>,
    throw_http_errors: bool,
    follow_redirect: bool,
    max_redirects: usize,
    method_rewriting: bool,
    retry_limit: u32,
    retry_strategy: Option<RetryStrategy>,
    username: Option<String>,
    password: Option<Secret<String>>,
    hooks: Hooks,
    client: ClientOptions,
}

impl IntoFuture for HttpClientBuilder {
    type Output = Result<ClientResponse, CommonError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    /// Send the request, as [`HttpClientBuilder::request`].
    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.request())
    }
}

impl Default for HttpClientBuilder {
    fn default() -> Self {
        Self {
            method: Method::GET,
            prefix_url: None,
            url: None,
            headers: IndexMap::new(),
            query: IndexMap::new(),
            body: None,
            timeout: None,
            throw_http_errors: true,
            follow_redirect: true,
            max_redirects: 10,
            method_rewriting: false,
            retry_limit: 2,
            retry_strategy: None,
            username: None,
            password: None,
            hooks: Hooks::default(),
            client: ClientOptions::default(),
        }
    }
}

impl Debug for HttpClientBuilder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HttpClientBuilder")
            .field("method", &self.method)
            .field("prefix_url", &self.prefix_url)
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl HttpClientBuilder {
    /// A builder with the default options.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new();
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Run something before each request is sent, as to write it in a log. It may change
    /// the request. It runs again for each redirect and each try.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().before_request(|request| {
    ///     request.headers.insert("x-request-id".to_string(), "abc".to_string());
    /// });
    /// ```
    pub fn before_request(
        mut self,
        hook: impl Fn(&mut ClientRequest) + Send + Sync + 'static,
    ) -> Self {
        self.hooks.before_request.push(Arc::new(hook));
        self
    }

    /// Run something before following a redirect. It receives the next request, which it
    /// may change, and the answer that asked for the redirect.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().before_redirect(|request, response| {
    ///     println!("{} sent to {}", response.status_code, request.url);
    /// });
    /// ```
    pub fn before_redirect(
        mut self,
        hook: impl Fn(&mut ClientRequest, &ClientResponse) + Send + Sync + 'static,
    ) -> Self {
        self.hooks.before_redirect.push(Arc::new(hook));
        self
    }

    /// Run something before the error of a request is returned. It may change the error.
    /// It does not run for a status when `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().before_error(|error| {
    ///     eprintln!("{error}");
    ///     error
    /// });
    /// ```
    pub fn before_error(
        mut self,
        hook: impl Fn(CommonError) -> CommonError + Send + Sync + 'static,
    ) -> Self {
        self.hooks.before_error.push(Arc::new(hook));
        self
    }

    /// Run something before a request is tried again. It receives the error and the
    /// number of the try, starting at 1.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().before_retry(|error, count| {
    ///     eprintln!("try {count} after: {error}");
    /// });
    /// ```
    pub fn before_retry(
        mut self,
        hook: impl Fn(&CommonError, u32) + Send + Sync + 'static,
    ) -> Self {
        self.hooks.before_retry.push(Arc::new(hook));
        self
    }

    /// Run something with each answer, as to write it in a log. It runs before an error
    /// status becomes an error.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().after_response(|response| {
    ///     println!("{} {}", response.status_code, response.text());
    /// });
    /// ```
    pub fn after_response(
        mut self,
        hook: impl Fn(&ClientResponse) + Send + Sync + 'static,
    ) -> Self {
        self.hooks.after_response.push(Arc::new(hook));
        self
    }

    /// Receive the body compressed, without decompressing it. It is decompressed by
    /// default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().decompress(false);
    /// ```
    pub fn decompress(mut self, decompress: bool) -> Self {
        self.client.decompress = decompress;
        self
    }

    /// The most time that one try of the request may take, with its body. Each redirect
    /// and each new try starts it again. There is no limit by default, only the ones of [`connect_timeout`](Self::connect_timeout) and
    /// [`read_timeout`](Self::read_timeout). With it, the server may take its time
    /// before it answers, unless `read_timeout()` is also set.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().timeout(Duration::from_secs(10));
    /// ```
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// The most time to connect to the server. It is 30 seconds by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().connect_timeout(Duration::from_secs(5));
    /// ```
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.client.connect_timeout = timeout;
        self
    }

    /// The most time without receiving data from the server, also while it prepares the
    /// answer. It is 30 seconds by default, unless [`timeout`](Self::timeout) is set:
    /// then only the whole time counts, so a slow API may take its time to answer.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().read_timeout(Duration::from_secs(60));
    /// ```
    pub fn read_timeout(mut self, timeout: Duration) -> Self {
        self.client.read_timeout = Some(timeout);
        self
    }

    /// What the request sends. JSON is sent with `content-type: application/json`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::{FormData, HttpClientBuilder};
    /// let json = HttpClientBuilder::new().body(json!({ "name": "Ana" }));
    /// let form = HttpClientBuilder::new().body(FormData::new().append("name", "Ana"));
    /// ```
    pub fn body(mut self, body: impl Into<Body>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Set one key of the JSON that the request sends. A body that is not a JSON object
    /// becomes one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().input("name", "Ana").input("age", 30);
    /// ```
    pub fn input(mut self, key: impl Into<String>, value: impl Into<crate::Value>) -> Self {
        let mut object = match self.body.take() {
            Some(Body::Json(crate::Value::Object(object))) => object,
            _ => serde_json::Map::new(),
        };

        object.insert(key.into(), value.into());
        self.body = Some(Body::Json(crate::Value::Object(object)));
        self
    }

    /// Change the builder only when the condition is true.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let debug = true;
    /// let builder = HttpClientBuilder::new().when(debug, |builder| builder.header("x-debug", "1"));
    /// ```
    pub fn when(self, condition: bool, change: impl FnOnce(Self) -> Self) -> Self {
        match condition {
            true => change(self),
            false => self,
        }
    }

    /// Change the builder only when there is a value, with the value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let tenant: Option<&str> = Some("acme");
    /// let builder =
    ///     HttpClientBuilder::new().when_some(tenant, |builder, tenant| builder.header("x-tenant", tenant));
    /// ```
    pub fn when_some<T>(self, value: Option<T>, change: impl FnOnce(Self, T) -> Self) -> Self {
        match value {
            Some(value) => change(self, value),
            None => self,
        }
    }

    /// Set a header. Its name is kept in lowercase.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().header("Authorization", "Bearer token");
    /// ```
    pub fn header(mut self, name: impl AsRef<str>, value: impl ToString) -> Self {
        self.headers
            .insert(name.as_ref().to_ascii_lowercase(), value.to_string());
        self
    }

    /// Set all the headers, removing the ones set before.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().headers([("accept", "text/html"), ("x-id", "1")]);
    /// ```
    pub fn headers<Name: AsRef<str>, Text: ToString>(
        mut self,
        headers: impl IntoIterator<Item = (Name, Text)>,
    ) -> Self {
        self.headers = headers
            .into_iter()
            .map(|(name, value)| (name.as_ref().to_ascii_lowercase(), value.to_string()))
            .collect();
        self
    }

    /// Set a header only when it is not set yet.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new()
    ///     .header("accept", "text/html")
    ///     .safe_header("accept", "application/json");
    /// ```
    pub fn safe_header(self, name: impl AsRef<str>, value: impl ToString) -> Self {
        match self
            .headers
            .contains_key(&name.as_ref().to_ascii_lowercase())
        {
            true => self,
            false => self.header(name, value),
        }
    }

    /// Remove a header.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().header("x-id", "1").remove_header("x-id");
    /// ```
    pub fn remove_header(mut self, name: impl AsRef<str>) -> Self {
        self.headers
            .shift_remove(&name.as_ref().to_ascii_lowercase());
        self
    }

    /// The start of every URL, as the address of an API. The URL of each request comes
    /// after it, with one `/` between them.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClientBuilder};
    /// # async fn run() -> Result<(), CommonError> {
    /// // Sends to https://api.example.com/v1/users
    /// let response =
    ///     HttpClientBuilder::new().prefix_url("https://api.example.com/v1").get("/users").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn prefix_url(mut self, prefix_url: impl Into<String>) -> Self {
        self.prefix_url = Some(prefix_url.into());
        self
    }

    /// The method of [`request`](Self::request). `get()` and the others set it themselves.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::{HttpClientBuilder, Method};
    /// let builder = HttpClientBuilder::new().method(Method::OPTIONS);
    /// ```
    pub fn method(mut self, method: Method) -> Self {
        self.method = method;
        self
    }

    /// The URL of the request. A `/` at the start is removed, so it joins the
    /// [`prefix_url`](Self::prefix_url).
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().url("https://api.example.com/users");
    /// ```
    pub fn url(mut self, url: impl Into<String>) -> Self {
        let url = url.into();

        self.url = Some(match url.strip_prefix('/') {
            Some(rest) => rest.to_string(),
            None => url,
        });
        self
    }

    /// Keep the cookies that servers send, and send them back. See [`CookieJar`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::{CookieJar, HttpClientBuilder};
    /// let builder = HttpClientBuilder::new().cookie_jar(CookieJar::new());
    /// ```
    pub fn cookie_jar(mut self, jar: CookieJar) -> Self {
        self.client.cookie_jar = Some(jar);
        self
    }

    /// Set all the query of the URL, removing the values set before.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().search_params([("page", 1), ("limit", 10)]);
    /// ```
    pub fn search_params<Name: Into<String>, Text: ToString>(
        mut self,
        query: impl IntoIterator<Item = (Name, Text)>,
    ) -> Self {
        self.query = query
            .into_iter()
            .map(|(name, value)| (name.into(), value.to_string()))
            .collect();
        self
    }

    /// Set a value of the query of the URL.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().query("page", 1).query("name", "Ana Lima");
    /// ```
    pub fn query(mut self, name: impl Into<String>, value: impl ToString) -> Self {
        self.query.insert(name.into(), value.to_string());
        self
    }

    /// Set a value of the query only when it is not set yet.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().query("page", 2).safe_query("page", 1);
    /// ```
    pub fn safe_query(self, name: impl Into<String>, value: impl ToString) -> Self {
        let name = name.into();

        match self.query.contains_key(&name) {
            true => self,
            false => self.query(name, value),
        }
    }

    /// Remove a value of the query.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().query("page", 1).remove_query("page");
    /// ```
    pub fn remove_query(mut self, name: &str) -> Self {
        self.query.shift_remove(name);
        self
    }

    /// Follow the redirects of the server. It does by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().follow_redirect(false);
    /// ```
    pub fn follow_redirect(mut self, follow: bool) -> Self {
        self.follow_redirect = follow;
        self
    }

    /// The same as [`follow_redirect`](Self::follow_redirect).
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().follow_redirects(false);
    /// ```
    pub fn follow_redirects(self, follow: bool) -> Self {
        self.follow_redirect(follow)
    }

    /// The most redirects to follow. It is 10 by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().max_redirects(3);
    /// ```
    pub fn max_redirects(mut self, max_redirects: usize) -> Self {
        self.max_redirects = max_redirects;
        self
    }

    /// Return a status that is not a success as an error. It does by default. When it does not,
    /// check [`ClientResponse::ok`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClientBuilder};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClientBuilder::new()
    ///     .throw_http_errors(false)
    ///     .get("https://api.example.com/users/1")
    ///     .await?;
    ///
    /// if !response.ok {
    ///     println!("the API answered {}", response.status_code);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn throw_http_errors(mut self, throw: bool) -> Self {
        self.throw_http_errors = throw;
        self
    }

    /// The user of the basic authentication.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().username("ana").password("secret");
    /// ```
    pub fn username(mut self, username: impl Into<String>) -> Self {
        self.username = Some(username.into());
        self
    }

    /// The password of the basic authentication.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().username("ana").password("secret");
    /// ```
    pub fn password(mut self, password: impl Into<String>) -> Self {
        self.password = Some(Secret::new(password.into()));
        self
    }

    /// Use HTTP/2 when the server accepts it. Only HTTP/1.1 is used by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().http2(true);
    /// ```
    pub fn http2(mut self, http2: bool) -> Self {
        self.client.http2 = http2;
        self
    }

    /// When the server answers with a redirect, such as 301 or 302, send a `GET` without
    /// the body. Only 303 does it by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().method_rewriting(true);
    /// ```
    pub fn method_rewriting(mut self, rewrite: bool) -> Self {
        self.method_rewriting = rewrite;
        self
    }

    /// How many more times to try a request that fails by the network or with a status
    /// such as 503. It is 2 by default, only for `GET`, `PUT`, `HEAD`, `DELETE`,
    /// `OPTIONS` and `TRACE`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().retry(0);
    /// ```
    pub fn retry(mut self, limit: u32) -> Self {
        self.retry_limit = limit;
        self
    }

    /// Choose the time until the next try. It receives the error, the number of the try,
    /// starting at 1, and the time that the default rules chose. Zero does not try again.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().retry(5).retry_strategy(|_, count, retry| {
    ///     match retry.computed_delay.is_zero() {
    ///         true => Duration::ZERO,
    ///         false => Duration::from_millis(200 * u64::from(count)),
    ///     }
    /// });
    /// ```
    pub fn retry_strategy(
        mut self,
        strategy: impl Fn(&CommonError, u32, &RetryObject) -> Duration + Send + Sync + 'static,
    ) -> Self {
        self.retry_strategy = Some(Arc::new(strategy));
        self
    }

    /// The address of this machine to send from, when it has more than one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().local_address([192, 168, 0, 2].into());
    /// ```
    pub fn local_address(mut self, address: IpAddr) -> Self {
        self.client.local_address = Some(address);
        self
    }

    /// Refuse a server whose certificate is not valid. It is `true` by default: only turn
    /// it off in tests.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().reject_unauthorized(false);
    /// ```
    pub fn reject_unauthorized(mut self, reject: bool) -> Self {
        self.https().reject_unauthorized = reject;
        self
    }

    /// Trust the authorities of these certificates, in PEM, instead of the ones of the
    /// system.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().certificate_authority(std::fs::read("ca.pem").unwrap_or_default());
    /// ```
    pub fn certificate_authority(mut self, pem: impl Into<Vec<u8>>) -> Self {
        self.https().certificate_authority = Some(pem.into());
        self
    }

    /// The certificate of this client, in PEM, for a server that asks for one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().certificate(std::fs::read("client.pem").unwrap_or_default());
    /// ```
    pub fn certificate(mut self, pem: impl Into<Vec<u8>>) -> Self {
        self.https().certificate = Some(pem.into());
        self
    }

    /// The private key of the certificate of this client, in PEM. It is kept in a
    /// [`Secret`], so it never goes to a log.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::HttpClientBuilder;
    /// let builder = HttpClientBuilder::new().key(std::fs::read("client.key").unwrap_or_default());
    /// ```
    pub fn key(mut self, pem: impl Into<Vec<u8>>) -> Self {
        self.https().key = Some(Secret::new(pem.into()));
        self
    }

    fn https(&mut self) -> &mut HttpsOptions {
        self.client.https.get_or_insert_with(HttpsOptions::default)
    }

    /// Send the request with its method, set by [`method`](Self::method), to its URL,
    /// set by [`url`](Self::url).
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClientBuilder, Method};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClientBuilder::new()
    ///     .method(Method::OPTIONS)
    ///     .url("https://api.example.com/users")
    ///     .request()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn request(self) -> Result<ClientResponse, CommonError> {
        send::read(self).await
    }

    /// Send the request and receive the body as it arrives, as to save a large file.
    /// Nothing is tried again, and the hooks of `after_response` do not run.
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::HttpClientBuilder;
    /// # async fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
    /// let mut stream =
    ///     HttpClientBuilder::new().url("https://example.com/video.mp4").stream().await?;
    /// let mut file = tokio::fs::File::create("video.mp4").await?;
    ///
    /// tokio::io::copy(&mut stream, &mut file).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn stream(self) -> Result<ClientStream, CommonError> {
        send::stream(self).await
    }

    /// Download the URL of the request to a path, and return the file. The file is only
    /// replaced when the download finishes, and a status that is not a success is always an
    /// error.
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached,
    /// [`CommonError::HttpStatus`] for a status that is not a success, and [`CommonError::Io`]
    /// when the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::{CommonError, HttpClientBuilder};
    /// # async fn run() -> Result<(), CommonError> {
    /// let file = HttpClientBuilder::new()
    ///     .header("authorization", "Bearer token")
    ///     .url("https://example.com/report.pdf")
    ///     .download(Path::storage("report.pdf"))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn download(self, path: impl AsRef<StdPath>) -> Result<File, CommonError> {
        send::download(self, path.as_ref()).await
    }

    /// Send a `GET`. An empty URL uses the one of [`url`](Self::url).
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClientBuilder};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClientBuilder::new().query("page", 2).get("https://api.example.com/users").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get(self, url: impl Into<String>) -> Result<ClientResponse, CommonError> {
        self.send(Method::GET, url.into()).await
    }

    /// Send a `POST`. An empty URL uses the one of [`url`](Self::url).
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::{CommonError, HttpClientBuilder};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClientBuilder::new()
    ///     .body(json!({ "name": "Ana" }))
    ///     .post("https://api.example.com/users")
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn post(self, url: impl Into<String>) -> Result<ClientResponse, CommonError> {
        self.send(Method::POST, url.into()).await
    }

    /// Send a `PUT`. An empty URL uses the one of [`url`](Self::url).
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::{CommonError, HttpClientBuilder};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClientBuilder::new()
    ///     .body(json!({ "name": "Ana" }))
    ///     .put("https://api.example.com/users/1")
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn put(self, url: impl Into<String>) -> Result<ClientResponse, CommonError> {
        self.send(Method::PUT, url.into()).await
    }

    /// Send a `PATCH`. An empty URL uses the one of [`url`](Self::url).
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::{CommonError, HttpClientBuilder};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClientBuilder::new()
    ///     .input("name", "Ana")
    ///     .patch("https://api.example.com/users/1")
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn patch(self, url: impl Into<String>) -> Result<ClientResponse, CommonError> {
        self.send(Method::PATCH, url.into()).await
    }

    /// Send a `DELETE`. An empty URL uses the one of [`url`](Self::url).
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClientBuilder};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClientBuilder::new().delete("https://api.example.com/users/1").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn delete(self, url: impl Into<String>) -> Result<ClientResponse, CommonError> {
        self.send(Method::DELETE, url.into()).await
    }

    /// Send a `HEAD`, which receives only the status and the headers. An empty URL uses
    /// the one of [`url`](Self::url).
    ///
    /// # Errors
    ///
    /// [`CommonError::HttpRequest`] when the server cannot be reached, and
    /// [`CommonError::HttpStatus`] for a status that is not a success, unless
    /// `throw_http_errors(false)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClientBuilder};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClientBuilder::new().head("https://example.com/logo.png").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn head(self, url: impl Into<String>) -> Result<ClientResponse, CommonError> {
        self.send(Method::HEAD, url.into()).await
    }

    async fn send(self, method: Method, url: String) -> Result<ClientResponse, CommonError> {
        let builder = self.method(method);
        let builder = match url.is_empty() {
            true => builder,
            false => builder.url(url),
        };

        builder.request().await
    }
}
