//! Fake answers for the requests of a test.
//!
//! Only the requests whose URL matches a pattern get a fake answer. The others go to
//! the network as always.

// An assert fails the test the way `assert!` does: with a panic. This module only exists
// with the feature `testing`, which only the tests turn on.
#![allow(clippy::panic)]

use std::collections::VecDeque;
use std::fmt::{self, Debug, Formatter};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use indexmap::IndexMap;
use serde_json::Value;

use super::{ClientRequest, HttpClient};

static FAKE: RwLock<Option<Fake>> = RwLock::new(None);

#[derive(Default)]
struct Fake {
    rules: Vec<(String, FakeAnswer)>,
    sent: Vec<ClientRequest>,
}

/// The fake of [`HttpClient`] in a test. [`HttpClient::fake()`] returns it.
///
/// It stays on until [`HttpFake::restore()`], even when this value is dropped, so a test
/// does not need to keep it.
///
/// # Examples
///
/// ```rust standalone_crate
/// # use athenna_common::prelude::*;
/// use athenna_common::HttpClient;
///
/// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
/// let http = HttpClient::fake().with("example.com/users/*", json!({ "name": "Ana" }));
///
/// let user: Value = HttpClient::get("https://example.com/users/7").await?.json()?;
///
/// assert_eq!(user["name"], "Ana");
/// http.assert_sent_count(1);
/// # Ok::<(), athenna_common::CommonError>(())
/// # })?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct HttpFake;

impl HttpClient {
    /// Turn on the fake of the HTTP client in a test. Each call adds to the same fake.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_common::prelude::*;
    /// use athenna_common::HttpClient;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// HttpClient::fake().with("example.com/orders", 503);
    ///
    /// // A `POST` is not tried again, so it fails at once.
    /// let error = HttpClient::post("https://example.com/orders").await.unwrap_err();
    ///
    /// assert!(error.to_string().contains("503"));
    /// # Ok::<(), athenna_common::CommonError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn fake() -> HttpFake {
        write().get_or_insert_with(Fake::default);

        HttpFake
    }

    /// A fake answer with a status, headers and a body, for [`HttpFake::with()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// use athenna_common::HttpClient;
    ///
    /// let _answer = HttpClient::response()
    ///     .status(402)
    ///     .header("x-request-id", "abc")
    ///     .json(json!({ "error": "card_declined" }));
    /// ```
    pub fn response() -> FakeResponse {
        FakeResponse::default()
    }

    /// Fake answers given one per request, in order, for [`HttpFake::with()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// use athenna_common::HttpClient;
    ///
    /// let _answers = HttpClient::sequence()
    ///     .push(503)
    ///     .push(json!({ "name": "Ana" }))
    ///     .when_empty(404);
    /// ```
    pub fn sequence() -> FakeSequence {
        FakeSequence::default()
    }

    /// A fake answer that fails as a connection that was refused.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_common::prelude::*;
    /// use athenna_common::{CommonError, HttpClient};
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// HttpClient::fake().with("example.com/*", HttpClient::failed_connection());
    ///
    /// let error = HttpClient::builder()
    ///     .retry(0)
    ///     .get("https://example.com/users")
    ///     .await
    ///     .unwrap_err();
    ///
    /// assert!(matches!(error, CommonError::HttpRequest { .. }));
    /// # Ok::<(), CommonError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn failed_connection() -> FakeAnswer {
        FakeAnswer::Failed
    }
}

impl HttpFake {
    /// Answer the requests whose URL matches the pattern. The pattern may be anywhere in
    /// the URL, and `*` takes any text. The first pattern that matches answers.
    ///
    /// The answer may be a status (`503`), a text, JSON, [`HttpClient::response()`],
    /// [`HttpClient::sequence()`], [`HttpClient::failed_connection()`] or a function
    /// that receives the request.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// use athenna_common::{ClientRequest, HttpClient};
    ///
    /// HttpClient::fake()
    ///     .with("example.com/users/*", json!({ "name": "Ana" }))
    ///     .with("example.com/health", 200)
    ///     .with("example.com/token", |request: &ClientRequest| {
    ///         match request.headers.contains_key("authorization") {
    ///             true => 200,
    ///             false => 401,
    ///         }
    ///     });
    /// ```
    pub fn with(self, pattern: impl Into<String>, answer: impl IntoFakeAnswer) -> Self {
        write()
            .get_or_insert_with(Fake::default)
            .rules
            .push((pattern.into(), answer.into_fake_answer()));

        self
    }

    /// Every request sent since the fake was turned on, the faked ones and the others.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_common::prelude::*;
    /// use athenna_common::HttpClient;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let http = HttpClient::fake().with("example.com/*", 200);
    ///
    /// HttpClient::get("https://example.com/users").await?;
    ///
    /// assert_eq!(http.sent()[0].url, "https://example.com/users");
    /// # Ok::<(), athenna_common::CommonError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn sent(&self) -> Vec<ClientRequest> {
        read()
            .as_ref()
            .map(|fake| fake.sent.clone())
            .unwrap_or_default()
    }

    /// Fail the test unless a request sent matches, as `assert_sent` of Laravel.
    ///
    /// # Panics
    ///
    /// When no request matches.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_common::prelude::*;
    /// use athenna_common::{HttpClient, Method};
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let http = HttpClient::fake().with("example.com/*", 201);
    ///
    /// HttpClient::post("https://example.com/users").await?;
    ///
    /// http.assert_sent(|request| request.method == Method::POST && request.url.ends_with("/users"));
    /// # Ok::<(), athenna_common::CommonError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[track_caller]
    pub fn assert_sent(&self, matches: impl Fn(&ClientRequest) -> bool) {
        let sent = self.sent();

        if !sent.iter().any(matches) {
            panic!("no request sent matches\n{}", describe(&sent));
        }
    }

    /// Fail the test if a request sent matches.
    ///
    /// # Panics
    ///
    /// When a request matches.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_common::prelude::*;
    /// use athenna_common::HttpClient;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let http = HttpClient::fake().with("example.com/*", 200);
    ///
    /// HttpClient::get("https://example.com/users").await?;
    ///
    /// http.assert_not_sent(|request| request.url.contains("/posts"));
    /// # Ok::<(), athenna_common::CommonError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[track_caller]
    pub fn assert_not_sent(&self, matches: impl Fn(&ClientRequest) -> bool) {
        let sent = self.sent();

        if sent.iter().any(matches) {
            panic!("a request sent matches\n{}", describe(&sent));
        }
    }

    /// Fail the test unless this many requests were sent. Each try counts.
    ///
    /// # Panics
    ///
    /// When another number of requests was sent.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_common::prelude::*;
    /// use athenna_common::HttpClient;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let http = HttpClient::fake().with("example.com/*", 200);
    ///
    /// HttpClient::get("https://example.com/a").await?;
    /// HttpClient::get("https://example.com/b").await?;
    ///
    /// http.assert_sent_count(2);
    /// # Ok::<(), athenna_common::CommonError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[track_caller]
    pub fn assert_sent_count(&self, count: usize) {
        let sent = self.sent();

        if sent.len() != count {
            panic!(
                "{} requests were sent, and not {count}\n{}",
                sent.len(),
                describe(&sent)
            );
        }
    }

    /// Fail the test if a request was sent.
    ///
    /// # Panics
    ///
    /// When a request was sent.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::HttpClient;
    ///
    /// let http = HttpClient::fake();
    ///
    /// http.assert_nothing_sent();
    /// ```
    #[track_caller]
    pub fn assert_nothing_sent(&self) {
        self.assert_sent_count(0);
    }

    /// Turn the fake off: every request goes to the network again.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::HttpClient;
    ///
    /// let http = HttpClient::fake().with("example.com/*", 200);
    ///
    /// http.restore();
    ///
    /// assert!(http.sent().is_empty());
    /// ```
    pub fn restore(&self) {
        restore();
    }
}

/// Turn the fake off, for `Mock::restore_all()` of `athenna-test`.
pub(crate) fn restore() {
    *write() = None;
}

/// The URL and the method of each request, to show in a failed assert. Never the
/// headers or the body, which may have a token.
fn describe(sent: &[ClientRequest]) -> String {
    if sent.is_empty() {
        return "No request was sent.".to_string();
    }

    sent.iter()
        .enumerate()
        .map(|(index, request)| {
            format!(
                "  request {}: {} {}",
                index + 1,
                request.method,
                super::send::safe_url(&request.url)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A fake answer: see [`HttpFake::with()`].
///
/// # Examples
///
/// ```
/// use athenna_common::{FakeAnswer, HttpClient};
///
/// let _: FakeAnswer = HttpClient::failed_connection();
/// ```
#[derive(Clone)]
pub enum FakeAnswer {
    /// A status, headers and a body.
    Response(FakeResponse),
    /// One answer per request, in order.
    Sequence(Arc<Mutex<FakeSequence>>),
    /// The connection fails.
    Failed,
    /// A function that receives the request.
    Function(Arc<dyn Fn(&ClientRequest) -> FakeAnswer + Send + Sync>),
}

impl Debug for FakeAnswer {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Response(response) => formatter.debug_tuple("Response").field(response).finish(),
            Self::Sequence(_) => formatter.write_str("Sequence"),
            Self::Failed => formatter.write_str("Failed"),
            Self::Function(_) => formatter.write_str("Function"),
        }
    }
}

/// What [`HttpFake::with()`] accepts as an answer.
///
/// # Examples
///
/// ```
/// # use athenna_common::prelude::*;
/// use athenna_common::IntoFakeAnswer;
///
/// let _ = 404.into_fake_answer();
/// let _ = json!({ "name": "Ana" }).into_fake_answer();
/// ```
pub trait IntoFakeAnswer {
    /// The fake answer.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::IntoFakeAnswer;
    ///
    /// let _ = "Hello".into_fake_answer();
    /// ```
    fn into_fake_answer(self) -> FakeAnswer;
}

impl IntoFakeAnswer for FakeAnswer {
    fn into_fake_answer(self) -> FakeAnswer {
        self
    }
}

impl IntoFakeAnswer for FakeResponse {
    fn into_fake_answer(self) -> FakeAnswer {
        FakeAnswer::Response(self)
    }
}

impl IntoFakeAnswer for FakeSequence {
    fn into_fake_answer(self) -> FakeAnswer {
        FakeAnswer::Sequence(Arc::new(Mutex::new(self)))
    }
}

impl IntoFakeAnswer for u16 {
    fn into_fake_answer(self) -> FakeAnswer {
        FakeResponse::default().status(self).into_fake_answer()
    }
}

impl IntoFakeAnswer for &str {
    fn into_fake_answer(self) -> FakeAnswer {
        FakeResponse::default().body(self).into_fake_answer()
    }
}

impl IntoFakeAnswer for String {
    fn into_fake_answer(self) -> FakeAnswer {
        FakeResponse::default().body(self).into_fake_answer()
    }
}

impl IntoFakeAnswer for Value {
    fn into_fake_answer(self) -> FakeAnswer {
        FakeResponse::default().json(self).into_fake_answer()
    }
}

impl<F, T> IntoFakeAnswer for F
where
    F: Fn(&ClientRequest) -> T + Send + Sync + 'static,
    T: IntoFakeAnswer,
{
    fn into_fake_answer(self) -> FakeAnswer {
        FakeAnswer::Function(Arc::new(move |request| self(request).into_fake_answer()))
    }
}

/// A fake answer with a status, headers and a body. [`HttpClient::response()`] creates
/// it, with the status 200 and no body.
///
/// # Examples
///
/// ```
/// use athenna_common::HttpClient;
///
/// let _answer = HttpClient::response().status(204);
/// ```
#[derive(Debug, Clone)]
pub struct FakeResponse {
    pub(super) status: u16,
    pub(super) headers: IndexMap<String, String>,
    pub(super) body: Vec<u8>,
}

impl Default for FakeResponse {
    fn default() -> Self {
        Self {
            status: 200,
            headers: IndexMap::new(),
            body: Vec::new(),
        }
    }
}

impl FakeResponse {
    /// The status of the answer.
    ///
    /// # Panics
    ///
    /// When the status is not from 100 to 999, so the test does not answer with another.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::HttpClient;
    ///
    /// let _answer = HttpClient::response().status(404);
    /// ```
    #[must_use]
    pub fn status(mut self, status: u16) -> Self {
        if !(100..=999).contains(&status) {
            panic!("the status {status} is not valid: it goes from 100 to 999");
        }

        self.status = status;
        self
    }

    /// A header of the answer. The name is kept in lowercase.
    ///
    /// # Panics
    ///
    /// When the name or the value cannot be a header.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::HttpClient;
    ///
    /// let _answer = HttpClient::response().header("Retry-After", "1");
    /// ```
    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        if http::header::HeaderName::from_bytes(name.as_bytes()).is_err() {
            panic!("`{name}` is not a valid name of a header");
        }

        // Without the value, which may be a token.
        if http::header::HeaderValue::from_str(value).is_err() {
            panic!("the value of the header `{name}` is not valid");
        }

        self.headers
            .insert(name.to_ascii_lowercase(), value.to_string());
        self
    }

    /// A JSON body, with `content-type: application/json`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// use athenna_common::HttpClient;
    ///
    /// let _answer = HttpClient::response().json(json!({ "name": "Ana" }));
    /// ```
    #[must_use]
    pub fn json(mut self, value: Value) -> Self {
        self.body = value.to_string().into_bytes();
        self.header("content-type", "application/json")
    }

    /// A body as it is: a text or bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::HttpClient;
    ///
    /// let _answer = HttpClient::response().body("Hello");
    /// ```
    #[must_use]
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }
}

/// Fake answers given one per request, in order. [`HttpClient::sequence()`] creates it.
/// When they end, the requests fail as a connection that was refused, unless
/// [`FakeSequence::when_empty()`] gives an answer.
///
/// # Examples
///
/// ```
/// use athenna_common::HttpClient;
///
/// let _answers = HttpClient::sequence().push(503).push(200);
/// ```
#[derive(Debug, Clone, Default)]
pub struct FakeSequence {
    answers: VecDeque<FakeAnswer>,
    when_empty: Option<Box<FakeAnswer>>,
}

impl FakeSequence {
    /// Add an answer at the end.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// use athenna_common::HttpClient;
    ///
    /// let _answers = HttpClient::sequence().push(json!({ "page": 1 })).push(json!({ "page": 2 }));
    /// ```
    #[must_use]
    pub fn push(mut self, answer: impl IntoFakeAnswer) -> Self {
        self.answers.push_back(answer.into_fake_answer());
        self
    }

    /// The answer of every request after the last one.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::HttpClient;
    ///
    /// let _answers = HttpClient::sequence().push(503).when_empty(200);
    /// ```
    #[must_use]
    pub fn when_empty(mut self, answer: impl IntoFakeAnswer) -> Self {
        self.when_empty = Some(Box::new(answer.into_fake_answer()));
        self
    }

    fn next(&mut self) -> FakeAnswer {
        match self.answers.pop_front() {
            Some(answer) => answer,
            None => self
                .when_empty
                .as_deref()
                .cloned()
                .unwrap_or(FakeAnswer::Failed),
        }
    }
}

/// What the fake gives to a request that is about to be sent.
pub(super) enum Faked {
    Response(FakeResponse),
    Failed,
}

/// The fake answer for the request, after it is written down. `None` when the fake is
/// off, or no pattern matches, so the request goes to the network.
pub(super) fn answer(request: &ClientRequest) -> Option<Faked> {
    let answer = {
        let mut fake = write();
        let fake = fake.as_mut()?;

        fake.sent.push(request.clone());
        fake.rules
            .iter()
            .find(|(pattern, _)| matches(pattern, &request.url))
            .map(|(_, answer)| answer.clone())?
    };

    // Without the lock, so a function may look at the fake.
    Some(resolve(answer, request))
}

fn resolve(answer: FakeAnswer, request: &ClientRequest) -> Faked {
    match answer {
        FakeAnswer::Response(response) => Faked::Response(response),
        FakeAnswer::Failed => Faked::Failed,
        FakeAnswer::Sequence(sequence) => {
            let next = sequence
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .next();

            resolve(next, request)
        }
        FakeAnswer::Function(function) => resolve(function(request), request),
    }
}

/// The pattern is anywhere in the URL, and `*` takes any text.
/// As in Laravel for Rust, the pattern matches anywhere in the URL, and a `*` takes any
/// text: each part between the `*` is found in order.
fn matches(pattern: &str, url: &str) -> bool {
    let mut rest = url;

    // The first place of each part leaves the most text for the next ones.
    for part in pattern.split('*').filter(|part| !part.is_empty()) {
        match rest.find(part) {
            Some(start) => rest = &rest[start + part.len()..],
            None => return false,
        }
    }

    true
}

fn read() -> std::sync::RwLockReadGuard<'static, Option<Fake>> {
    FAKE.read().unwrap_or_else(PoisonError::into_inner)
}

fn write() -> std::sync::RwLockWriteGuard<'static, Option<Fake>> {
    FAKE.write().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn a_pattern_matches_anywhere_and_the_star_takes_any_text() {
        assert!(matches(
            "example.com/users/*",
            "https://example.com/users/7"
        ));
        assert!(matches("*", "https://example.com/"));
        assert!(matches("", "https://example.com/"));
        assert!(matches("example.com", "https://example.com/"));
        assert!(matches("example.com", "https://example.com/users?page=2"));
        assert!(matches("api.*.com/v1", "https://api.example.com/v1/users"));
        assert!(matches("*b*b", "https://a.b/b"));
        assert!(!matches("example.com/posts", "https://example.com/users"));
        assert!(!matches("b*a", "https://a.b"));
        assert!(!matches("*b*b", "https://ab"));
    }
}
