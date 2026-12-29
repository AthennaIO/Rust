//! Requests to the application in the tests, without a server.

use std::fmt::{self, Debug, Display, Formatter};
use std::future::{Future, IntoFuture};
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;

use athenna_common::{Json, Value};
use bytes::Bytes;
use http::header::HOST;
use http::{HeaderMap, Method};
use http_body_util::{BodyExt, Full};
use serde::Serialize;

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
        }
    }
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
    async fn send(self) -> TestResponse {
        if let Err(error) = Route::register() {
            panic!("{}", error.message);
        }

        let mut url = self.url;

        if !self.query.is_empty() {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(&self.query)
                .finish();
            let joiner = if url.contains('?') { '&' } else { '?' };

            url = format!("{url}{joiner}{query}");
        }

        let mut builder = http::Request::builder().method(self.method).uri(&url);

        for (name, value) in &self.headers {
            builder = builder.header(name, value);
        }

        let has_host = self
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(HOST.as_str()));

        if !has_host {
            builder = builder.header(HOST, "localhost");
        }

        let request = match builder.body(Full::new(self.body.unwrap_or_default())) {
            Ok(request) => request,
            Err(error) => panic!("the test request to `{url}` is not valid: {error}"),
        };
        let connection = Connection {
            remote: Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
            local: None,
            secure: false,
        };
        let response = dispatch(request, connection).await;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let finished = response.extensions().get::<Finished>().cloned();
        let body = match response.into_body().collect().await {
            Ok(body) => body.to_bytes(),
            Err(error) => panic!("the body of the answer to `{url}` could not be read: {error}"),
        };

        // The terminators and the log run after the body, so a test sees what they did.
        if let Some(finished) = finished {
            finished.wait().await;
        }

        TestResponse {
            status,
            headers,
            body,
        }
    }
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
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// Route::get("/empty", async |ctx: Context| ctx.response.status(204).send(()));
    ///
    /// TestRequest::new().get("/empty").await.assert_header_deep_equal(json!({}));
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
