//! The request that a method receives.

use std::fmt::{self, Debug, Formatter};
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::sync::{Arc, LazyLock, OnceLock};

use athenna_common::{Exception, Json, Result, Value};
use bytes::Bytes;
use http::{HeaderMap, Method, Uri, Version};
use serde::de::DeserializeOwned;
use smallvec::SmallVec;

use crate::body::{BodyStream, Streamed};
use crate::exceptions::{NotFoundException, UnprocessableEntityException};
use crate::filters::{FiltersParser, RequestFiltersOptions};
use crate::rate_limit::RateLimit;
use crate::response::headers_to_json;
use crate::router::Compiled;
use crate::schema::{Part, RouteSchema, Untyped, Validated};
use crate::session::Session;
use crate::trust::{Host, Id};
use crate::upload::{UploadedFile, Uploads};

/// What the server read of a request. The code of the macros uses it.
#[doc(hidden)]
pub struct RequestParts {
    pub(crate) id: Id,
    pub(crate) method: Method,
    pub(crate) uri: Uri,
    pub(crate) version: Version,
    /// The host and the port, from the `Host` header, or the address of the server.
    pub(crate) host: Host,
    pub(crate) secure: bool,
    /// The protocol and the host, as `https://example.com`, once asked for.
    pub(crate) origin: OnceLock<Arc<str>>,
    /// The address of the client, after the trusted proxies.
    pub(crate) client: Option<IpAddr>,
    /// The address of the connection.
    pub(crate) remote: Option<SocketAddr>,
    pub(crate) local: Option<SocketAddr>,
    pub(crate) headers: Headers,
    pub(crate) params: Params,
    /// The query as JSON, once asked for.
    pub(crate) query: OnceLock<Arc<Value>>,
    /// The body, once read: after the limits of the route, which have the request before.
    pub(crate) received: OnceLock<Received>,
    /// The route that answers, or nothing, as in a 404.
    pub(crate) route: Option<Arc<Compiled>>,
    /// The parts that the `RouteSchema` of the route validated, once it read them.
    pub(crate) validated: OnceLock<Box<Validated>>,
    /// The body of a route with `.stream_body()`.
    pub(crate) streamed: OnceLock<Arc<Streamed>>,
    /// The limits of the route that counted the request before its body.
    pub(crate) counted: OnceLock<Vec<Arc<RateLimit>>>,
    /// The session of the request, for `old()`.
    pub(crate) session: Session,
    /// The fields of the body of the `RouteSchema` that never go back to a form, as its
    /// `Password` ones, read only when a form goes back.
    pub(crate) write_only: OnceLock<fn() -> Vec<String>>,
    /// The connection, for a request that asks for another protocol.
    pub(crate) upgrade: crate::upgrade::Slot,
}

/// The headers of a request. Most requests read one or two of them, so the JSON with all
/// is only made for who asks for it.
pub(crate) struct Headers {
    pub(crate) map: HeaderMap,
    json: OnceLock<Arc<Value>>,
}

impl Drop for Headers {
    fn drop(&mut self) {
        crate::helmet::keep_spare(std::mem::take(&mut self.map));
    }
}

impl Headers {
    pub(crate) fn new(map: HeaderMap) -> Self {
        Self {
            map,
            json: OnceLock::new(),
        }
    }

    /// All the headers as JSON, by their names in lower case.
    pub(crate) fn json(&self) -> &Arc<Value> {
        self.json
            .get_or_init(|| Arc::new(headers_to_json(&self.map)))
    }

    /// The value of a header that came once, with only the characters that need no change.
    /// The JSON has the others.
    fn one(&self, name: &str) -> Option<&str> {
        let mut values = self.map.get_all(name).iter();
        let first = values.next()?;

        if values.next().is_some() || name.eq_ignore_ascii_case("set-cookie") {
            return None;
        }

        first.to_str().ok()
    }
}

tokio::task_local! {
    /// The request that runs now, for the URLs and for the files of its body.
    static CURRENT: Scope;
}

/// What the code of a request knows without its context.
pub(crate) enum Scope {
    Request(Arc<RequestParts>),
    /// A stream, which only needs the protocol and the host, so the files of the form do not
    /// wait for its end.
    Origin(Arc<str>),
}

impl Scope {
    /// Run a part of a request knowing it.
    pub(crate) fn run<F: Future>(self, future: F) -> impl Future<Output = F::Output> {
        CURRENT.scope(self, future)
    }

    /// The protocol and the host of the request that runs now, if there is one.
    pub(crate) fn origin() -> Option<String> {
        CURRENT
            .try_with(|scope| match scope {
                Self::Request(parts) => parts.origin().to_string(),
                Self::Origin(origin) => origin.to_string(),
            })
            .ok()
    }

    /// The files of the request that runs now.
    #[cfg(feature = "validator")]
    pub(crate) fn files() -> Option<Arc<Uploads>> {
        CURRENT
            .try_with(|scope| match scope {
                Self::Request(parts) => parts.files().cloned(),
                Self::Origin(_) => None,
            })
            .ok()
            .flatten()
    }
}

/// The parameters of a path, by the names of its route. The JSON with all is only made for
/// who asks for it.
pub(crate) struct Params {
    names: Arc<[String]>,
    values: SmallVec<[String; 2]>,
    json: OnceLock<Arc<Value>>,
}

impl Params {
    pub(crate) fn new(names: Arc<[String]>, values: SmallVec<[String; 2]>) -> Self {
        Self {
            names,
            values,
            json: OnceLock::new(),
        }
    }

    pub(crate) fn json(&self) -> &Arc<Value> {
        self.json.get_or_init(|| {
            let fields = self
                .names
                .iter()
                .cloned()
                .zip(self.values.iter().cloned().map(Value::from))
                .collect();

            Arc::new(Value::Object(fields))
        })
    }

    fn one(&self, name: &str) -> Option<&str> {
        let index = self.names.iter().rposition(|each| each == name)?;

        self.values.get(index).map(String::as_str)
    }

    /// The size of the longest one.
    pub(crate) fn longest(&self) -> usize {
        self.values.iter().map(String::len).max().unwrap_or(0)
    }
}

/// The body of a request, read into memory.
pub(crate) struct Received {
    pub(crate) body: Arc<Value>,
    pub(crate) raw: Bytes,
    /// The files of a form. The last copy deletes them.
    pub(crate) uploads: Option<Arc<Uploads>>,
}

/// The body of a request that has none, or that did not read it yet.
static NO_BODY: LazyLock<Arc<Value>> =
    LazyLock::new(|| Arc::new(Value::Object(serde_json::Map::new())));

impl RequestParts {
    /// The protocol and the host, as `https://example.com`.
    pub(crate) fn origin(&self) -> &Arc<str> {
        self.origin.get_or_init(|| {
            let protocol = if self.secure { "https" } else { "http" };

            format!("{protocol}://{}", self.host.as_str()).into()
        })
    }

    pub(crate) fn query(&self) -> &Arc<Value> {
        self.query.get_or_init(|| {
            Arc::new(crate::dispatch::fields(
                self.uri.query().unwrap_or_default().as_bytes(),
            ))
        })
    }

    pub(crate) fn body(&self) -> &Arc<Value> {
        self.received
            .get()
            .map_or(&*NO_BODY, |received| &received.body)
    }

    /// The path of the route, as `/orders/:id`. Without a route, the path of the request.
    pub(crate) fn route_url(&self) -> &str {
        self.route
            .as_ref()
            .map_or_else(|| self.uri.path(), |route| &route.url)
    }

    pub(crate) fn files(&self) -> Option<&Arc<Uploads>> {
        self.received.get()?.uploads.as_ref()
    }

    fn streamed(&self) -> &Arc<Streamed> {
        self.streamed.get_or_init(Streamed::unused)
    }

    /// Who called `.stream_body()` in the route, which most routes do not.
    fn has_stream(&self) -> Option<&Arc<Streamed>> {
        self.streamed.get()
    }
}

/// The request of a context: its URL, its parameters, its query, its headers and its
/// body.
///
/// `ctx.request.param("id")` and the other functions read the parts as text and JSON, in
/// any route. `params()`, `queries()`, `body()` and `headers()` give the parts with the
/// types of the [`RouteSchema`] of the route.
///
/// Once the `RouteSchema` validated a part, every function reads the validated one: its
/// fields after their rules, as `trim`, with `"3"` read as `3`. The body and the query keep
/// only the fields of their types. The parameters and the headers keep the others too.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn show(ctx: Context) -> Result<Response> {
///     let id: u64 = ctx.request.param("id")?;
///     let page: u32 = ctx.request.query("page")?.unwrap_or(1);
///
///     ctx.response.send(json!({ "id": id, "page": page }))
/// }
/// ```
pub struct Request<S: RouteSchema = Untyped> {
    pub(crate) parts: Arc<RequestParts>,
    pub(crate) schema: Arc<S>,
}

impl<S: RouteSchema> Clone for Request<S> {
    fn clone(&self) -> Self {
        Self {
            parts: Arc::clone(&self.parts),
            schema: Arc::clone(&self.schema),
        }
    }
}

impl<S: RouteSchema> Debug for Request<S> {
    /// The method and the URL, never the headers or the body, which may have a secret.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Request")
            .field("method", &self.parts.method)
            .field("url", &self.parts.uri.path())
            .finish_non_exhaustive()
    }
}

impl<S: RouteSchema> Request<S> {
    /// The id of the request, a UUID.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     let id = ctx.request.id().to_string();
    ///
    ///     ctx.response.header("X-Request-Id", &id).send(())
    /// }
    /// ```
    pub fn id(&self) -> &str {
        self.parts.id.as_str()
    }

    /// The IP address of who made the request, as `203.0.113.7`.
    ///
    /// It is the address of the connection. Behind a proxy of `http.trusted_proxies`, it
    /// is the address of the client that the proxy wrote in `X-Forwarded-For`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "ip": ctx.request.ip() }))
    /// }
    /// ```
    pub fn ip(&self) -> String {
        self.address().to_string()
    }

    /// The address of the client, as `ip()` gives it.
    pub(crate) fn address(&self) -> IpAddr {
        self.parts
            .client
            .or_else(|| self.parts.remote.map(|address| address.ip()))
            .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST))
    }

    /// The host of the request, without the port, as `example.com`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     let tenant = ctx.request.hostname().split('.').next().unwrap_or_default();
    ///
    ///     ctx.response.send(json!({ "tenant": tenant }))
    /// }
    /// ```
    pub fn hostname(&self) -> &str {
        split_host(self.parts.host.as_str()).0
    }

    /// The port of the request: the one of the `Host` header, or the one of the server.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "port": ctx.request.port() }))
    /// }
    /// ```
    pub fn port(&self) -> u16 {
        if let Some(port) = split_host(self.parts.host.as_str()).1 {
            return port;
        }

        match (self.parts.local, self.parts.secure) {
            (Some(local), _) => local.port(),
            (None, true) => 443,
            (None, false) => 80,
        }
    }

    /// The version of HTTP, as `1.1` or `2.0`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "version": ctx.request.version() }))
    /// }
    /// ```
    pub fn version(&self) -> &'static str {
        match self.parts.version {
            Version::HTTP_09 => "0.9",
            Version::HTTP_10 => "1.0",
            Version::HTTP_2 => "2.0",
            Version::HTTP_3 => "3.0",
            _ => "1.1",
        }
    }

    /// Tell if the URL of the request is one of [`Route::signed_url()`] or
    /// [`Route::temporary_signed_url()`], not changed nor expired, out of the names of
    /// `http.signed_urls.ignore`, as the middleware `signed_url` checks. It is false for a URL
    /// that works once, which only the middleware marks as used.
    ///
    /// [`Route::signed_url()`]: crate::Route::signed_url
    /// [`Route::temporary_signed_url()`]: crate::Route::temporary_signed_url
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn unsubscribe(ctx: Context) -> Result<Response> {
    ///     if !ctx.request.has_valid_signature() {
    ///         return Err(ForbiddenException::new("This link is not valid."));
    ///     }
    ///
    ///     ctx.response.send(())
    /// }
    /// ```
    pub fn has_valid_signature(&self) -> bool {
        crate::urls::is_signed(self)
    }

    /// Read what the user typed in the form that failed its validation, to fill it again,
    /// with dots for a field inside another, as `address.city`. `None` when it is missing
    /// or of another type. A password never comes back, nor a file.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn create(ctx: Context) -> Result<Response> {
    ///     let email: String = ctx.request.old("email")?.unwrap_or_default();
    ///
    ///     ctx.response.send(json!({ "email": email }))
    /// }
    /// ```
    pub fn old<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        self.parts.session.old(key)
    }

    /// Tell if the client asks for JSON, as an API or a script, and not for a page: its
    /// `Accept` has a JSON type, or it is a request of a script, `X-Requested-With:
    /// XMLHttpRequest`, that accepts any type. A form that fails its validation goes back
    /// to its page, and these get the 422 in JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     match ctx.request.expects_json() {
    ///         true => ctx.response.send(json!({ "name": "Ana" })),
    ///         false => ctx.response.html("<h1>Ana</h1>"),
    ///     }
    /// }
    /// ```
    pub fn expects_json(&self) -> bool {
        let accept = self.header("accept").unwrap_or_default();
        let kinds = || {
            accept
                .split(',')
                .map(|kind| kind.split(';').next().unwrap_or_default().trim())
        };
        let json = kinds().any(|kind| kind.ends_with("/json") || kind.ends_with("+json"));
        let script = self
            .header("x-requested-with")
            .is_some_and(|with| with.eq_ignore_ascii_case("XMLHttpRequest"));
        let any = accept.trim().is_empty() || kinds().any(|kind| kind == "*/*");

        json || (script && any)
    }

    /// The protocol and the host of the request, as `https://example.com`.
    pub(crate) fn origin(&self) -> Arc<str> {
        Arc::clone(self.parts.origin())
    }

    /// The protocol of the request: `http` or `https`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "secure": ctx.request.protocol() == "https" }))
    /// }
    /// ```
    pub fn protocol(&self) -> &'static str {
        if self.parts.secure { "https" } else { "http" }
    }

    /// The method of the request, as `GET`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "method": ctx.request.method() }))
    /// }
    /// ```
    pub fn method(&self) -> &str {
        self.parts.method.as_str()
    }

    /// The name of the route, given by `.name()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "route": ctx.request.route_name() }))
    /// }
    ///
    /// Route::get("/orders/:id", show).name("orders.show");
    /// ```
    pub fn route_name(&self) -> Option<&str> {
        self.parts.route.as_ref()?.name.as_deref()
    }

    /// The path of the request, without the query, as `/orders/7`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "path": ctx.request.base_url() }))
    /// }
    /// ```
    pub fn base_url(&self) -> &str {
        self.parts.uri.path()
    }

    /// The path of the request with the protocol and the host, as
    /// `https://example.com/orders/7`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "url": ctx.request.base_host_url() }))
    /// }
    /// ```
    pub fn base_host_url(&self) -> String {
        self.host_url(self.base_url())
    }

    /// The path of the route, as `/orders/:id`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "route": ctx.request.route_url() }))
    /// }
    /// ```
    pub fn route_url(&self) -> &str {
        self.parts.route_url()
    }

    /// The path of the route with the protocol and the host, as
    /// `https://example.com/orders/:id`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "route": ctx.request.route_host_url() }))
    /// }
    /// ```
    pub fn route_host_url(&self) -> String {
        self.host_url(self.route_url())
    }

    /// The path of the request with the query, as `/orders?page=2`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "url": ctx.request.original_url() }))
    /// }
    /// ```
    pub fn original_url(&self) -> &str {
        self.parts
            .uri
            .path_and_query()
            .map_or("/", |path| path.as_str())
    }

    /// The path of the request with the query, the protocol and the host, as
    /// `https://example.com/orders?page=2`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "url": ctx.request.original_host_url() }))
    /// }
    /// ```
    pub fn original_host_url(&self) -> String {
        self.host_url(self.original_url())
    }

    /// The parameters of the path, with the type of the schema of the route. Without a
    /// schema, a JSON object of texts, as `{ "id": "7" }`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     let id = ctx.request.params()["id"].as_str().unwrap_or_default().to_string();
    ///
    ///     ctx.response.send(json!({ "id": id }))
    /// }
    /// ```
    pub fn params(&self) -> &S::Params {
        self.schema.params(&self.parts)
    }

    /// The query, with the type of the schema of the route. Without a schema, a JSON object
    /// whose values are texts, or lists of texts when a name repeats, as
    /// `{ "page": "2", "tag": ["a", "b"] }`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(ctx.request.queries())
    /// }
    /// ```
    pub fn queries(&self) -> &S::Query {
        self.schema.query(&self.parts)
    }

    /// The body, with the type of the schema of the route. Without a schema, the JSON of
    /// the body, `{}` when there is none. A form, `application/x-www-form-urlencoded`, is
    /// a JSON object as well: `address[city]` is the field `city` of `address`,
    /// `items[0][sku]` the `sku` of the first item of `items`, and a repeated name, or a
    /// name with `[]` as `tags[]`, is a list. A text, `text/plain`, is a JSON text. In a
    /// form with files, `multipart/form-data`, each file has an entry in its place, which
    /// `file()` reads, so `only()` and `except()` carry it too.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn store(ctx: Context) -> Result<Response> {
    ///     ctx.response.status(201).send(ctx.request.body())
    /// }
    /// ```
    pub fn body(&self) -> &S::Body {
        self.schema.body(&self.parts)
    }

    /// The headers, with the type of the schema of the route. Without a schema, a JSON
    /// object, with the names in lower case and the values joined by `, ` when a name
    /// repeats.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     let agent = ctx.request.headers()["user-agent"].clone();
    ///
    ///     ctx.response.send(json!({ "agent": agent }))
    /// }
    /// ```
    pub fn headers(&self) -> &S::Headers {
        self.schema.headers(&self.parts)
    }

    /// Read a parameter of the path, as a text or a number.
    ///
    /// # Errors
    ///
    /// A 404 when the parameter is not of the type, as `/orders/abc` for a number, and a
    /// 500 when the route has no such parameter.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     let id: u64 = ctx.request.param("id")?;
    ///     let path: String = ctx.request.param("*")?; // the part of `*`, in `/files/*`
    ///
    ///     ctx.response.send(json!({ "id": id, "path": path }))
    /// }
    /// ```
    pub fn param<T: FromStr>(&self, name: &str) -> Result<T> {
        let value = if self.parts.has_validated(Part::Params) {
            self.parts
                .part(Part::Params)
                .get(name)
                .and_then(Value::as_str)
        } else {
            self.parts.params.one(name)
        };
        let Some(value) = value else {
            return Err(Exception::new(format!(
                "The route {} has no parameter `{name}`.",
                self.parts.route_url()
            )));
        };

        value.parse().map_err(|_| self.not_found())
    }

    /// Read a value of the query, as a text, a number or a boolean. When the name repeats,
    /// the first value. A name with `[]`, as `tags[]=a`, is a list under `tags`, and one
    /// inside another, as `filter[status]=paid`, is read as `filter.status` or as
    /// `filter[status]`.
    ///
    /// # Errors
    ///
    /// A 422 when the value is not of the type, as `?page=abc` for a number.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let page: u32 = ctx.request.query("page")?.unwrap_or(1);
    ///     let search: Option<String> = ctx.request.query("search")?;
    ///
    ///     ctx.response.send(json!({ "page": page, "search": search }))
    /// }
    /// ```
    pub fn query<T: FromStr>(&self, name: &str) -> Result<Option<T>> {
        let query = self.parts.part(Part::Query);
        // A name with dots, as `hub.challenge`, is a key as it is first.
        let found = query
            .get(name)
            .or_else(|| Json::get(query, &crate::body::field_path(name)));
        let value = match found {
            None => return Ok(None),
            Some(Value::Array(values)) => values.first().and_then(Value::as_str),
            Some(value) => value.as_str(),
        };
        let invalid = || {
            UnprocessableEntityException::new(format!("The query parameter `{name}` is not valid."))
        };

        value
            .ok_or_else(invalid)?
            .parse()
            .map(Some)
            .map_err(|_| invalid())
    }

    /// Read a header, without a difference of case in its name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     let token = ctx.request.header("Authorization").unwrap_or_default();
    ///
    ///     ctx.response.send(json!({ "logged": !token.is_empty() }))
    /// }
    /// ```
    pub fn header(&self, name: &str) -> Option<&str> {
        if !self.parts.has_validated(Part::Headers)
            && let Some(value) = self.parts.headers.one(name)
        {
            return Some(value);
        }

        self.parts
            .part(Part::Headers)
            .get(name.to_ascii_lowercase())
            .and_then(Value::as_str)
    }

    /// Read a cookie that the browser sent, decrypted. `None` when it did not send it, or
    /// when its value was changed, expired, or came from another key. A cookie of
    /// `http.cookies.plain` comes as it was sent.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     let theme = ctx.request.cookie("theme").unwrap_or_else(|| "light".to_string());
    ///
    ///     ctx.response.send(format!("Your theme is {theme}"))
    /// }
    /// ```
    pub fn cookie(&self, name: &str) -> Option<String> {
        let header = self.header("cookie")?;
        let (_, value) = crate::cookie::pairs(header).find(|(each, _)| *each == name)?;

        crate::cookie::decode(name, value)
    }

    /// Every cookie that the browser sent and that could be read, by name, as
    /// [`cookie()`](Self::cookie) reads each one.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(ctx.request.cookies())
    /// }
    /// ```
    pub fn cookies(&self) -> Value {
        let mut cookies = serde_json::Map::new();

        for (name, value) in self
            .header("cookie")
            .into_iter()
            .flat_map(crate::cookie::pairs)
        {
            if !cookies.contains_key(name)
                && let Some(value) = crate::cookie::decode(name, value)
            {
                cookies.insert(name.to_string(), Value::from(value));
            }
        }

        Value::Object(cookies)
    }

    /// Read a field of the body, with dots for a field inside another, as `address.city`,
    /// or with brackets, as `address[city]`.
    ///
    /// # Errors
    ///
    /// A 422 when the field is not of the type.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn store(ctx: Context) -> Result<Response> {
    ///     let city: Option<String> = ctx.request.input("address.city")?;
    ///     let tags: Vec<String> = ctx.request.input("tags")?.unwrap_or_default();
    ///
    ///     ctx.response.send(json!({ "city": city, "tags": tags }))
    /// }
    /// ```
    pub fn input<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let Some(value) = Json::get(self.parts.part(Part::Body), &crate::body::field_path(key))
        else {
            return Ok(None);
        };

        serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|_| {
                UnprocessableEntityException::new(format!(
                    "The field `{key}` of the body is not valid."
                ))
            })
    }

    /// The same as [`input()`](Self::input).
    ///
    /// # Errors
    ///
    /// A 422 when the field is not of the type.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn store(ctx: Context) -> Result<Response> {
    ///     let name: String = ctx.request.payload("name")?.unwrap_or_default();
    ///
    ///     ctx.response.send(json!({ "name": name }))
    /// }
    /// ```
    pub fn payload<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        self.input(key)
    }

    /// The fields of the body with these names, and no other.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let changes = ctx.request.only(["name", "email"]); // `role` is left out
    ///
    ///     ctx.response.send(changes)
    /// }
    /// ```
    pub fn only<K: AsRef<str>>(&self, keys: impl IntoIterator<Item = K>) -> Value {
        let keys: Vec<K> = keys.into_iter().collect();

        self.filter_body(|key| keys.iter().any(|each| each.as_ref() == key))
    }

    /// The fields of the body, without the ones with these names.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let changes = ctx.request.except(["role"]);
    ///
    ///     ctx.response.send(changes)
    /// }
    /// ```
    pub fn except<K: AsRef<str>>(&self, keys: impl IntoIterator<Item = K>) -> Value {
        let keys: Vec<K> = keys.into_iter().collect();

        self.filter_body(|key| !keys.iter().any(|each| each.as_ref() == key))
    }

    /// The body as it arrived, before it became JSON, as to check the signature of a
    /// webhook. Empty for a form with files, `multipart/form-data`, whose files are not
    /// kept in memory, and in a route with `.stream_body()`, whose method reads the body
    /// with `stream()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn webhook(ctx: Context) -> Result<Response> {
    ///     let size = ctx.request.raw_body().len();
    ///
    ///     ctx.response.send(json!({ "size": size }))
    /// }
    /// ```
    pub fn raw_body(&self) -> &[u8] {
        self.parts
            .received
            .get()
            .map_or(&[], |received| &received.raw)
    }

    /// Tell if the body is a form with files, `multipart/form-data`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "form": ctx.request.is_multipart() }))
    /// }
    /// ```
    pub fn is_multipart(&self) -> bool {
        self.header("content-type")
            .and_then(|value| value.split(';').next())
            .is_some_and(|essence| essence.trim().eq_ignore_ascii_case("multipart/form-data"))
    }

    /// The first file of a field of the form. A field named `photos[]` is `photos`, and
    /// one inside another, as `docs[resume]`, is `docs.resume` or `docs[resume]`. `None`
    /// when the user chose no file.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let Some(avatar) = ctx.request.file("avatar") else {
    ///         return ctx.response.status(422).send(json!({ "error": "Send an avatar." }));
    ///     };
    ///
    ///     ctx.response.send(json!({ "size": avatar.size() }))
    /// }
    /// ```
    pub fn file(&self, name: &str) -> Option<UploadedFile> {
        self.parts.files()?.of(name).next().cloned()
    }

    /// Every file of a field of the form, and inside it, in the order the user chose
    /// them. A field named `photos[]` is `photos`, and `photos` has `photos[0]` and
    /// `photos[1]` too.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn store(ctx: Context) -> Result<Response> {
    ///     let photos = ctx.request.files("photos");
    ///
    ///     ctx.response.send(json!({ "photos": photos.len() }))
    /// }
    /// ```
    pub fn files(&self, name: &str) -> Vec<UploadedFile> {
        self.parts
            .files()
            .map(|files| files.of(name).cloned().collect())
            .unwrap_or_default()
    }

    /// Every file of the form, of every field, in the order they arrived. `field()` says
    /// the field of each.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn store(ctx: Context) -> Result<Response> {
    ///     let fields: Vec<String> = ctx
    ///         .request
    ///         .all_files()
    ///         .iter()
    ///         .map(|file| file.field().to_string())
    ///         .collect();
    ///
    ///     ctx.response.send(json!({ "fields": fields }))
    /// }
    /// ```
    pub fn all_files(&self) -> Vec<UploadedFile> {
        self.parts
            .files()
            .map(|uploads| uploads.files.clone())
            .unwrap_or_default()
    }

    /// The body, in pieces as it arrives, in a route with `.stream_body()`, as for a big
    /// file that goes to a disk without staying in memory. It is taken once.
    ///
    /// # Errors
    ///
    /// A 500 when the route has no `.stream_body()`, as its body was read before the
    /// middlewares, or when the body was already taken.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::put("/videos/:id", async |ctx: Context| {
    ///     let mut body = ctx.request.stream()?;
    ///     let mut size = 0;
    ///
    ///     while let Some(chunk) = body.chunk().await? {
    ///         size += chunk.len();
    ///     }
    ///
    ///     ctx.response.send(json!({ "size": size }))
    /// })
    /// .stream_body()
    /// .upload_limit(2.gigabytes())
    /// .timeout(None);
    /// ```
    pub fn stream(&self) -> Result<BodyStream> {
        self.parts.streamed().take()
    }

    /// Let the body of a route with `.stream_body()` go, when its method did not take it.
    pub(crate) fn release_stream(&self) {
        if let Some(streamed) = self.parts.has_stream() {
            streamed.release();
        }
    }

    /// Tell if the limit counted the request before its body.
    pub(crate) fn counted(&self, limit: &RateLimit) -> bool {
        self.parts
            .counted
            .get()
            .into_iter()
            .flatten()
            .any(|counted| std::ptr::eq(Arc::as_ptr(counted), limit))
    }

    /// The error that stopped the body of a route with `.stream_body()`.
    pub(crate) fn stopped_stream(&self) -> Option<Exception> {
        self.parts.has_stream()?.stopped()
    }

    /// Read the filters of a list from the query: `page`, `limit`, `search`, `select`,
    /// `includes`, `where` and `order_by`. The methods of [`RequestFiltersOptions`] say
    /// what the client may send, and `.await` reads them.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// // GET /users?page=1&where=status:=:active,age:>=:18&order_by=-created_at
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let filters = ctx.request.filters().wheres(["status", "age"]).await?;
    ///
    ///     ctx.response.send(json!({ "where": filters.wheres }))
    /// }
    /// ```
    pub fn filters(&self) -> RequestFiltersOptions {
        FiltersParser::parse(self.parts.part(Part::Query).clone())
    }

    fn filter_body(&self, keep: impl Fn(&str) -> bool) -> Value {
        let Value::Object(body) = self.parts.part(Part::Body) else {
            return Value::Object(serde_json::Map::new());
        };

        body.iter()
            .filter(|(key, _)| keep(key))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<serde_json::Map<_, _>>()
            .into()
    }

    fn host_url(&self, path: &str) -> String {
        format!("{}://{}{path}", self.protocol(), self.parts.host.as_str())
    }

    pub(crate) fn not_found(&self) -> athenna_common::Exception {
        not_found(&self.parts.method, self.original_url())
    }
}

/// The error of a request that no route answers.
pub(crate) fn not_found(method: &Method, url: &str) -> athenna_common::Exception {
    NotFoundException::new(format!("Route {method}:{url} not found"))
}

/// The host and the port of `example.com:8080`, or of `[::1]:8080`.
fn split_host(host: &str) -> (&str, Option<u16>) {
    let colon = match host.strip_prefix('[') {
        Some(rest) => rest.find(']').map(|end| end + 2),
        None => host.rfind(':'),
    };

    match colon {
        Some(colon) if host.as_bytes().get(colon) == Some(&b':') => {
            (&host[..colon], host[colon + 1..].parse().ok())
        }
        _ => (host, None),
    }
}
