//! Fake services for the WebSockets of a test.
//!
//! The messages pass through the same protocol as in a real connection, in memory. Only the
//! URLs that match a pattern are fake, and the others go to the network as always.

// An assert fails the test as `assert!` does. This module only exists with `testing`.
#![allow(clippy::panic)]

use std::fmt::{self, Debug, Formatter};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockWriteGuard};

use athenna_common::__private::fakes;
use http::HeaderMap;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::protocol::Role;
use url::Url;

use crate::connect::safe_url;
use crate::engine::{self, Options};
use crate::fake_answer::Answer;
use crate::{FakeAnswer, IntoFakeAnswer, Message, Socket, WebSocket, WebSocketError};

static FAKE: RwLock<Option<Fake>> = RwLock::new(None);

/// The bytes that the connection in memory holds.
const MEMORY: usize = 64 * 1024;

#[derive(Default)]
struct Fake {
    rules: Vec<(String, FakeAnswer)>,
    connections: Vec<FakeConnection>,
    sent: Arc<Mutex<Vec<Message>>>,
}

/// The fake of [`WebSocket`] in a test. [`WebSocket::fake()`] returns it.
///
/// It stays on until [`restore()`](Self::restore), even when this value is dropped.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
/// let fake = WebSocket::fake().with("api.example.com/live", [json!({ "text": "Good morning" })]);
///
/// let mut socket = WebSocket::connect("wss://api.example.com/live").await?;
/// socket.send(json!({ "type": "start" })).await?;
/// let message = socket.receive().await?.unwrap();
///
/// assert_eq!(message.json::<Value>()?["text"], "Good morning");
/// fake.assert_sent_count(1);
/// # Ok::<(), Exception>(())
/// # })?;
/// # Ok::<(), Exception>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct WebSocketFake;

impl WebSocket {
    /// Turn on the fake of the WebSockets in a test. Each call adds to the same fake.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// WebSocket::fake().with("api.example.com/*", 401);
    ///
    /// let error = WebSocket::connect("wss://api.example.com/live").await.unwrap_err();
    ///
    /// assert!(matches!(error, WebSocketError::Refused { status: 401, .. }));
    /// # });
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn fake() -> WebSocketFake {
        fakes::on_restore(restore);
        write().get_or_insert_with(Fake::default);

        WebSocketFake
    }
}

impl WebSocketFake {
    /// Answer the connections whose URL has this pattern, where `*` takes any text. The
    /// answer is a status that refuses, a list of messages, or a function with the
    /// [`Socket`] of the service.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// WebSocket::fake().with("api.example.com/echo", |mut socket: Socket| async move {
    ///     while let Some(message) = socket.receive().await? {
    ///         socket.send(format!("you said {}", message.text()?)).await?;
    ///     }
    ///
    ///     Ok(())
    /// });
    ///
    /// let mut socket = WebSocket::connect("wss://api.example.com/echo").await?;
    /// socket.send("hi").await?;
    ///
    /// assert_eq!(socket.receive().await?.unwrap().text()?, "you said hi");
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn with(self, pattern: impl Into<String>, answer: impl IntoFakeAnswer) -> Self {
        write()
            .get_or_insert_with(Fake::default)
            .rules
            .push((pattern.into(), answer.into_fake_answer()));

        self
    }

    /// The connections that the code opened, also the ones that were refused.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let fake = WebSocket::fake().with("api.example.com/*", ["ready"]);
    ///
    /// WebSocket::connect("wss://api.example.com/live").header("X-Key", "abc").await?;
    ///
    /// assert_eq!(fake.connections()[0].header("x-key"), Some("abc"));
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn connections(&self) -> Vec<FakeConnection> {
        write()
            .as_ref()
            .map(|fake| fake.connections.clone())
            .unwrap_or_default()
    }

    /// The messages that the code sent to the fake services, in order.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_websocket::prelude::*;
    /// assert!(WebSocket::fake().sent().is_empty());
    /// ```
    pub fn sent(&self) -> Vec<Message> {
        write()
            .as_ref()
            .map(|fake| {
                fake.sent
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
            })
            .unwrap_or_default()
    }

    /// Check that one of the messages sent passes the test.
    ///
    /// # Panics
    ///
    /// When no message passes.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let fake = WebSocket::fake().with("api.example.com/*", ["ready"]);
    /// let socket = WebSocket::connect("wss://api.example.com/live").await?;
    ///
    /// socket.send("start").await?;
    ///
    /// fake.assert_sent(|message| message.text().is_ok_and(|text| text == "start"));
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    #[track_caller]
    pub fn assert_sent(&self, matches: impl Fn(&Message) -> bool) {
        let sent = self.sent();

        assert!(
            sent.iter().any(matches),
            "No message sent passes the test. The messages were: {sent:?}"
        );
    }

    /// Check how many messages were sent.
    ///
    /// # Panics
    ///
    /// When the number is another one.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_websocket::prelude::*;
    /// WebSocket::fake().assert_sent_count(0);
    /// ```
    #[track_caller]
    pub fn assert_sent_count(&self, count: usize) {
        let sent = self.sent();

        assert!(
            sent.len() == count,
            "Expected {count} messages, but {} were sent: {sent:?}",
            sent.len()
        );
    }

    /// Turn the fake off and forget what it kept.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_websocket::prelude::*;
    /// let fake = WebSocket::fake().with("api.example.com/*", 401);
    ///
    /// fake.restore();
    ///
    /// assert!(fake.connections().is_empty());
    /// ```
    pub fn restore(&self) {
        restore();
    }
}

/// A connection that the code opened to a fake service.
///
/// # Examples
///
/// ```rust standalone_crate
/// # use athenna_websocket::prelude::*;
/// let connections = WebSocket::fake().connections();
///
/// assert!(connections.iter().all(|connection| connection.url().starts_with("wss://")));
/// ```
#[derive(Clone)]
pub struct FakeConnection {
    url: String,
    headers: HeaderMap,
}

impl FakeConnection {
    /// The whole URL, with its query.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_websocket::{FakeConnection, prelude::*};
    /// fn asked_portuguese(connection: &FakeConnection) -> bool {
    ///     connection.url().contains("language=pt")
    /// }
    /// ```
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The value of a header of the request. The case of the name does not matter.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_websocket::{FakeConnection, prelude::*};
    /// fn has_key(connection: &FakeConnection) -> bool {
    ///     connection.header("Authorization") == Some("Bearer key")
    /// }
    /// ```
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }
}

impl Debug for FakeConnection {
    /// Without the query and the headers, which may have a token.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let url = self.url.split('?').next().unwrap_or_default();

        formatter
            .debug_struct("FakeConnection")
            .field("url", &url)
            .finish_non_exhaustive()
    }
}

/// The answer for a connection, when a pattern has its URL.
pub(crate) fn answer(url: &Url, request: &Request) -> Option<FakeAnswer> {
    let mut fake = write();
    let fake = fake.as_mut()?;
    let answer = fake
        .rules
        .iter()
        .find(|(pattern, _)| fakes::url_matches(pattern, url.as_str()))
        .map(|(_, answer)| answer.clone())?;

    fake.connections.push(FakeConnection {
        url: url.to_string(),
        headers: request.headers().clone(),
    });

    Some(answer)
}

/// Open a connection in memory to the fake service.
pub(crate) async fn open(
    answer: FakeAnswer,
    url: &Url,
    protocol: Option<String>,
    options: Options,
) -> Result<Socket, WebSocketError> {
    let service = match answer.0 {
        Answer::Service(service) => service,
        Answer::Refused(status) => {
            return Err(WebSocketError::Refused {
                url: safe_url(url),
                status,
                body: Message::from(""),
            });
        }
    };
    let (near, far) = tokio::io::duplex(MEMORY);
    let config = Some(options.protocol());
    let near = WebSocketStream::from_raw_socket(near, Role::Client, config).await;
    let far = WebSocketStream::from_raw_socket(far, Role::Server, None).await;
    let sent = write().get_or_insert_with(Fake::default).sent.clone();

    tokio::spawn(service(engine::start(far, protocol.clone(), options)));

    Ok(engine::start(near, protocol, options).recorded(sent))
}

fn restore() {
    *write() = None;
}

fn write() -> RwLockWriteGuard<'static, Option<Fake>> {
    FAKE.write().unwrap_or_else(PoisonError::into_inner)
}
