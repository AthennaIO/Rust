//! The request that a method receives.

use std::fmt::{self, Debug, Formatter};
use std::net::SocketAddr;
use std::str::FromStr;
use std::sync::{Arc, OnceLock};

use athenna_common::{Exception, Json, Result, Value};
use bytes::Bytes;
use http::{Method, Uri, Version};
use serde::de::DeserializeOwned;

use crate::exceptions::{NotFoundException, UnprocessableEntityException};
use crate::filters::{FiltersParser, RequestFiltersOptions};
use crate::schema::{Part, RouteSchema, Untyped, Validated};

/// What the server read of a request. The code of the macros uses it.
#[doc(hidden)]
pub struct RequestParts {
    pub(crate) id: String,
    pub(crate) method: Method,
    pub(crate) uri: Uri,
    pub(crate) version: Version,
    /// The host and the port, from the `Host` header, or the address of the server.
    pub(crate) host: String,
    pub(crate) secure: bool,
    pub(crate) remote: Option<SocketAddr>,
    pub(crate) local: Option<SocketAddr>,
    pub(crate) headers: Value,
    pub(crate) params: Value,
    pub(crate) query: Value,
    pub(crate) body: Value,
    pub(crate) raw_body: Bytes,
    pub(crate) route_name: Option<String>,
    pub(crate) route_url: String,
    /// The parts that the `RouteSchema` of the route validated, once it read them.
    pub(crate) validated: OnceLock<Validated>,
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
        &self.parts.id
    }

    /// The IP address of who made the request, as `203.0.113.7`.
    ///
    /// It is the address of the connection: behind a proxy, it is the address of the
    /// proxy.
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
        self.parts.remote.map_or_else(
            || "127.0.0.1".to_string(),
            |address| address.ip().to_string(),
        )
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
        split_host(&self.parts.host).0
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
        if let Some(port) = split_host(&self.parts.host).1 {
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
        self.parts.route_name.as_deref()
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
        &self.parts.route_url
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
    /// a JSON object as well, and a text, `text/plain`, a JSON text.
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
        let Some(value) = self
            .parts
            .part(Part::Params)
            .get(name)
            .and_then(Value::as_str)
        else {
            return Err(Exception::new(format!(
                "The route {} has no parameter `{name}`.",
                self.parts.route_url
            )));
        };

        value.parse().map_err(|_| self.not_found())
    }

    /// Read a value of the query, as a text, a number or a boolean. When the name repeats,
    /// the first value.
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
        let value = match self.parts.part(Part::Query).get(name) {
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
        self.parts
            .part(Part::Headers)
            .get(name.to_ascii_lowercase())
            .and_then(Value::as_str)
    }

    /// Read a field of the body, with dots for a field inside another, as `address.city`.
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
        let Some(value) = Json::get(self.parts.part(Part::Body), key) else {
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
    /// webhook.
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
        &self.parts.raw_body
    }

    /// Read the filters of a list from the query: `page`, `limit`, `search`, `select`,
    /// `includes`, `where` and `orderby`. The methods of [`RequestFiltersOptions`] say
    /// what the client may send, and `.await` reads them.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// // GET /users?page=1&where=status:=:active,age:>=:18&orderby=-createdAt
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
        format!("{}://{}{path}", self.protocol(), self.parts.host)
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
