use std::fmt::{self, Debug, Display, Formatter};
use std::future::{Future, IntoFuture};
use std::pin::Pin;
use std::time::Duration;

use http::{HeaderName, HeaderValue};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use url::Url;

use crate::dial;
use crate::engine::Options;
use crate::{Socket, WebSocketError};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Many proxies cut a connection that is quiet for 60 seconds.
const PING_INTERVAL: Duration = Duration::from_secs(30);

/// Enough for the audio of a service that the project chose.
const MAX_MESSAGE_SIZE: usize = 16 * 1024 * 1024;

/// The smallest interval that the clock of tokio takes.
const SHORTEST_INTERVAL: Duration = Duration::from_millis(1);

/// Connect to WebSockets.
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// # async fn run() -> Result<()> {
/// let mut socket = WebSocket::connect("wss://api.example.com/live").await?;
///
/// socket.send(json!({ "type": "start" })).await?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Copy)]
pub struct WebSocket;

impl WebSocket {
    /// Connect to a WebSocket of another service. `.await` opens the connection, after the
    /// options.
    ///
    /// A connection that is lost does not open again by itself: the token of its URL may be
    /// valid only once, and only the project knows what to send again.
    ///
    /// # Errors
    ///
    /// [`WebSocketError::Refused`] when the service answers with a status, as a 401,
    /// [`WebSocketError::Connection`] when it cannot be reached and
    /// [`WebSocketError::Timeout`] when it takes too long.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run(key: String) -> Result<()> {
    /// let socket = WebSocket::connect("wss://api.example.com/live")
    ///     .header("Authorization", format!("Bearer {key}"))
    ///     .query("language", "pt")
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn connect(url: impl Into<String>) -> PendingSocket {
        PendingSocket {
            url: url.into(),
            query: Vec::new(),
            headers: Vec::new(),
            protocols: Vec::new(),
            connect_timeout: CONNECT_TIMEOUT,
            options: Options {
                max_message_size: MAX_MESSAGE_SIZE,
                ping_interval: PING_INTERVAL,
            },
        }
    }
}

/// A connection that did not open yet. [`WebSocket::connect()`] creates it, and `.await`
/// opens it.
///
/// # Examples
///
/// ```no_run
/// # use athenna_common::prelude::*;
/// # use athenna_websocket::prelude::*;
/// # async fn run() -> Result<()> {
/// let pending = WebSocket::connect("wss://api.example.com/live").query("model", "voice-1");
/// let socket = pending.await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "the connection only opens with `.await`"]
pub struct PendingSocket {
    url: String,
    query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
    protocols: Vec<String>,
    connect_timeout: Duration,
    options: Options,
}

impl PendingSocket {
    /// Send a header in the request that opens the connection, as `Authorization`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_websocket::prelude::*;
    /// let pending = WebSocket::connect("wss://api.example.com/live")
    ///     .header("Authorization", "Bearer key");
    /// # drop(pending);
    /// ```
    pub fn header(mut self, name: impl Into<String>, value: impl Display) -> Self {
        self.headers.push((name.into(), value.to_string()));
        self
    }

    /// Add a parameter to the query of the URL, which is encoded for you.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_websocket::prelude::*;
    /// let pending = WebSocket::connect("wss://api.example.com/live")
    ///     .query("model", "voice-1")
    ///     .query("sample_rate", 16_000);
    /// # drop(pending);
    /// ```
    pub fn query(mut self, name: impl Into<String>, value: impl Display) -> Self {
        self.query.push((name.into(), value.to_string()));
        self
    }

    /// The protocols you can speak, the best one first. The service chooses one of them,
    /// which [`Socket::protocol()`] gives, or the connection fails.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_websocket::prelude::*;
    /// let pending = WebSocket::connect("wss://api.example.com/live").protocols(["realtime"]);
    /// # drop(pending);
    /// ```
    pub fn protocols<T: Into<String>>(mut self, protocols: impl IntoIterator<Item = T>) -> Self {
        self.protocols = protocols.into_iter().map(Into::into).collect();
        self
    }

    /// The most the connection may take to open. 10 seconds by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// let pending = WebSocket::connect("wss://api.example.com/live").connect_timeout(3.seconds());
    /// # drop(pending);
    /// ```
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// The biggest message to receive, in bytes. 16 MB by default. A bigger one closes the
    /// connection.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_websocket::prelude::*;
    /// let pending = WebSocket::connect("wss://api.example.com/live").max_message_size(64 * 1024);
    /// # drop(pending);
    /// ```
    pub fn max_message_size(mut self, bytes: usize) -> Self {
        self.options.max_message_size = bytes;
        self
    }

    /// How often to send a ping, which keeps a quiet connection open. 30 seconds by default.
    /// A service that is silent for two of them is taken as lost.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// let pending = WebSocket::connect("wss://api.example.com/live").ping_interval(10.seconds());
    /// # drop(pending);
    /// ```
    pub fn ping_interval(mut self, every: Duration) -> Self {
        self.options.ping_interval = every.max(SHORTEST_INTERVAL);
        self
    }

    async fn open(self) -> Result<Socket, WebSocketError> {
        let url = self.full_url()?;
        let request = self.request(&url)?;

        #[cfg(feature = "testing")]
        if let Some(answer) = crate::fake::answer(&url, &request) {
            return crate::fake::open(
                answer,
                &url,
                self.protocols.into_iter().next(),
                self.options,
            )
            .await;
        }

        tokio::time::timeout(
            self.connect_timeout,
            dial::open(&url, request, self.options),
        )
        .await
        .unwrap_or_else(|_| {
            Err(WebSocketError::Timeout {
                url: safe_url(&url),
                timeout: self.connect_timeout,
            })
        })
    }

    fn full_url(&self) -> Result<Url, WebSocketError> {
        let mut url = Url::parse(&self.url).map_err(|error| invalid_url(&error.to_string()))?;

        if !matches!(url.scheme(), "ws" | "wss") {
            return Err(invalid_url("it does not start with ws:// or wss://"));
        }

        if !url.username().is_empty() || url.password().is_some() {
            return Err(invalid_url("it has a user or a password"));
        }

        url.set_fragment(None);

        if !self.query.is_empty() {
            url.query_pairs_mut().extend_pairs(&self.query);
        }

        Ok(url)
    }

    fn request(&self, url: &Url) -> Result<Request, WebSocketError> {
        let mut request = url
            .as_str()
            .into_client_request()
            .map_err(|_| invalid_url("it cannot be sent in a request"))?;

        for (name, value) in &self.headers {
            let (name, value) = header(name, value)?;

            request.headers_mut().insert(name, value);
        }

        if !self.protocols.is_empty() {
            let name = http::header::SEC_WEBSOCKET_PROTOCOL;
            let value = HeaderValue::from_str(&self.protocols.join(", "))
                .map_err(|_| invalid_header(name.as_str()))?;

            request.headers_mut().insert(name, value);
        }

        Ok(request)
    }
}

/// Read a header of the project. The ones that open the WebSocket are of Athenna.
fn header(name: &str, value: &str) -> Result<(HeaderName, HeaderValue), WebSocketError> {
    let parsed = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid_header(name))?;
    let is_ours = matches!(parsed.as_str(), "connection" | "upgrade")
        || parsed.as_str().starts_with("sec-websocket-");

    if is_ours {
        return Err(invalid_header(name));
    }

    let value = HeaderValue::from_str(value).map_err(|_| invalid_header(name))?;

    Ok((parsed, value))
}

fn invalid_header(name: &str) -> WebSocketError {
    WebSocketError::InvalidHeader {
        name: name.to_string(),
    }
}

fn invalid_url(reason: &str) -> WebSocketError {
    WebSocketError::InvalidUrl {
        reason: reason.to_string(),
    }
}

/// The URL without its query, which may have a token.
pub(crate) fn safe_url(url: &Url) -> String {
    let mut url = url.clone();

    url.set_query(None);
    url.to_string()
}

impl Debug for PendingSocket {
    /// Without the URL and the headers, which may have a token.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PendingSocket")
            .field("protocols", &self.protocols)
            .field("connect_timeout", &self.connect_timeout)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl IntoFuture for PendingSocket {
    type Output = Result<Socket, WebSocketError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.open())
    }
}
