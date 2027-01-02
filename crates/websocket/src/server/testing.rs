use std::fmt::{self, Debug, Formatter};
use std::future::Future;
use std::ops::{Deref, DerefMut};
use std::time::Duration;

use athenna_common::Value;
use athenna_http::__private::upgrade;
use athenna_http::{PendingRequest, TestResponse};
use serde::Serialize;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::protocol::Role;

use crate::engine::{self, Options};
use crate::{Message, Socket};

/// How long an assert waits for a message.
const SOON: Duration = Duration::from_secs(5);

const OPTIONS: Options = Options {
    max_message_size: 16 * 1024 * 1024,
    ping_interval: Duration::from_secs(30),
    waiting: engine::WAITING,
};

/// Gives the requests of `TestRequest` the `.websocket()`, which opens a WebSocket in place
/// of waiting for an answer. It needs no port.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<()> {
/// WebSocket::route("/echo", async |_: Context, mut socket: Socket| {
///     while let Some(message) = socket.receive().await? {
///         socket.send(message.text()?).await?;
///     }
///
///     Ok(())
/// });
///
/// let mut socket = TestRequest::new().get("/echo").websocket().await;
///
/// socket.send("hello").await?;
/// socket.assert_receives("hello").await;
/// # Ok(())
/// # }
/// ```
pub trait SocketRequest {
    /// Open a WebSocket with the headers, the session and the query of the request.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// let socket = TestRequest::new().get("/missing").websocket().await;
    ///
    /// socket.assert_refused(404);
    /// # }
    /// ```
    fn websocket(self) -> impl Future<Output = TestSocket> + Send;
}

impl SocketRequest for PendingRequest {
    async fn websocket(self) -> TestSocket {
        let request = self
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", generate_key());
        let (response, connection) = upgrade::open(request).await;
        let Some(connection) = connection else {
            return TestSocket {
                socket: None,
                response,
            };
        };
        let protocol = response
            .header("sec-websocket-protocol")
            .map(ToString::to_string);
        let stream =
            WebSocketStream::from_raw_socket(connection, Role::Client, Some(OPTIONS.protocol()))
                .await;

        TestSocket {
            socket: Some(engine::start(stream, protocol, OPTIONS)),
            response,
        }
    }
}

/// The client of a WebSocket in a test, from the `.websocket()` of a request. It has every
/// function of [`Socket`], which fail the test when the connection was refused.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// WebSocket::route("/hello", async |_: Context, socket: Socket| {
///     socket.send(json!({ "hello": "world" })).await?;
///
///     Ok(())
/// });
///
/// let mut socket = TestRequest::new().get("/hello").websocket().await;
///
/// socket.assert_receives(json!({ "hello": "world" })).await;
/// socket.assert_closed(1000).await;
/// # }
/// ```
pub struct TestSocket {
    socket: Option<Socket>,
    response: TestResponse,
}

impl TestSocket {
    /// The answer to the request: the 101, or the refusal.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// let socket = TestRequest::new().get("/missing").websocket().await;
    ///
    /// socket.response().assert_status_code(404);
    /// # }
    /// ```
    pub fn response(&self) -> &TestResponse {
        &self.response
    }

    /// Fail the test unless the connection was refused with this status.
    ///
    /// # Panics
    ///
    /// When it opened, or when the status is another one.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// TestRequest::new().get("/missing").websocket().await.assert_refused(404);
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_refused(&self, status: u16) -> &Self {
        self.response.assert_status_code(status);
        self
    }

    /// Wait for the next message, and fail the test unless it is this value: a JSON, or a
    /// text as it is.
    ///
    /// # Panics
    ///
    /// When another message comes, when the connection closes, or after 5 seconds.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_common::prelude::*;
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # WebSocket::route("/hi", async |_: Context, socket: Socket| Ok(socket.send("hi").await?));
    /// # let mut socket = TestRequest::new().get("/hi").websocket().await;
    /// socket.assert_receives("hi").await;
    /// # }
    /// ```
    #[allow(clippy::panic, reason = "an assert of a test")]
    pub async fn assert_receives(&mut self, expected: impl Serialize) -> &mut Self {
        let Ok(expected) = serde_json::to_value(expected) else {
            panic!("the value that the test expects cannot be written as JSON");
        };

        match self.next().await {
            Some(message) => {
                let received = read(&message, &expected);

                assert!(
                    received == expected,
                    "expected the message {expected}, but it was {received}"
                );
            }
            None => panic!(
                "expected the message {expected}, but the connection closed with the code {:?}",
                self.close_code()
            ),
        }

        self
    }

    /// Read until the connection closes, and fail the test unless it was with this code.
    ///
    /// # Panics
    ///
    /// When the code is another one, or after 5 seconds without a message.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// # use athenna_common::prelude::*;
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// # WebSocket::route("/hi", async |_: Context, _: Socket| Ok(()));
    /// # let mut socket = TestRequest::new().get("/hi").websocket().await;
    /// socket.assert_closed(1000).await;
    /// # }
    /// ```
    pub async fn assert_closed(&mut self, code: u16) -> &mut Self {
        while self.next().await.is_some() {}

        let closed = self.close_code();

        assert!(
            closed == Some(code),
            "expected the connection to close with {code}, but it was {closed:?}"
        );
        self
    }

    /// The next message, or nothing once the connection ended.
    #[allow(clippy::panic, reason = "an assert of a test")]
    async fn next(&mut self) -> Option<Message> {
        match tokio::time::timeout(SOON, self.receive()).await {
            // A lost connection has the code 1006, which the asserts show.
            Ok(received) => received.unwrap_or_default(),
            Err(_) => panic!("no message came in {SOON:?}"),
        }
    }
}

/// A message as the JSON to compare. A text that is not one stays as it is.
fn read(message: &Message, expected: &Value) -> Value {
    let Ok(text) = message.text() else {
        return Value::Null;
    };

    if expected.is_string() {
        return Value::from(text);
    }

    message.json().unwrap_or_else(|_| Value::from(text))
}

impl Deref for TestSocket {
    type Target = Socket;

    #[allow(clippy::panic, reason = "a test that uses a refused connection fails")]
    fn deref(&self) -> &Socket {
        match &self.socket {
            Some(socket) => socket,
            None => panic!("{}", refused(&self.response)),
        }
    }
}

impl DerefMut for TestSocket {
    #[allow(clippy::panic, reason = "a test that uses a refused connection fails")]
    fn deref_mut(&mut self) -> &mut Socket {
        match &mut self.socket {
            Some(socket) => socket,
            None => panic!("{}", refused(&self.response)),
        }
    }
}

fn refused(response: &TestResponse) -> String {
    format!("the WebSocket was refused: {response:?}")
}

impl Debug for TestSocket {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TestSocket")
            .field("socket", &self.socket)
            .finish_non_exhaustive()
    }
}
