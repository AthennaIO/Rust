use std::fmt::{self, Debug, Formatter};
use std::future::Future;
#[cfg(all(feature = "testing", feature = "client"))]
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use crate::engine::LOST_CODE;
use crate::sender::Outgoing;
use crate::{Message, SocketSender, WebSocketError};

/// The most bytes that the reason of a close may have, from the protocol.
const MAX_REASON: usize = 123;

/// How a connection ended.
#[derive(Debug, Clone)]
pub(crate) struct Ending {
    pub(crate) code: u16,
    reason: String,
}

impl Ending {
    pub(crate) fn new(code: u16, reason: String) -> Self {
        Self { code, reason }
    }

    pub(crate) fn lost() -> Self {
        Self::new(LOST_CODE, String::new())
    }
}

/// An open connection, which sends and receives messages.
///
/// Receive in a loop, also when you only send: after 16 messages that nobody received, the
/// reading stops and the other side may close the connection. Dropping the socket and its
/// senders closes it.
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
/// while let Some(message) = socket.receive().await? {
///     println!("{}", message.text()?);
/// }
/// # Ok(())
/// # }
/// ```
pub struct Socket {
    sender: SocketSender,
    incoming: mpsc::Receiver<Result<Message, WebSocketError>>,
    protocol: Option<String>,
}

impl Socket {
    pub(crate) fn new(
        outgoing: mpsc::Sender<Outgoing>,
        incoming: mpsc::Receiver<Result<Message, WebSocketError>>,
        ending: watch::Receiver<Option<Ending>>,
        protocol: Option<String>,
    ) -> Self {
        Self {
            sender: SocketSender::new(outgoing, ending),
            incoming,
            protocol,
        }
    }

    /// Keep a copy of what is sent, for the asserts of the fake.
    #[cfg(all(feature = "testing", feature = "client"))]
    pub(crate) fn recorded(mut self, sent: Arc<Mutex<Vec<Message>>>) -> Self {
        self.sender.record(sent);
        self
    }

    /// Send a value as JSON, or a text as it is. See [`SocketSender::send()`].
    ///
    /// # Errors
    ///
    /// The ones of [`SocketSender::send()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run(socket: Socket) -> Result<()> {
    /// socket.send(json!({ "type": "start", "language": "pt" })).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn send(
        &self,
        value: impl Serialize,
    ) -> impl Future<Output = Result<(), WebSocketError>> + Send {
        self.sender.send(value)
    }

    /// Send bytes, as audio. See [`SocketSender::send_bytes()`].
    ///
    /// # Errors
    ///
    /// The ones of [`SocketSender::send_bytes()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run(socket: Socket, audio: Vec<u8>) -> Result<()> {
    /// socket.send_bytes(audio).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn send_bytes(&self, bytes: impl Into<Vec<u8>>) -> Result<(), WebSocketError> {
        self.sender.send_bytes(bytes).await
    }

    /// Wait for the next message. `None` means that the connection was closed, and
    /// [`close_code()`](Self::close_code) says how.
    ///
    /// It may be used in `tokio::select!`: a wait that is dropped loses no message.
    ///
    /// # Errors
    ///
    /// [`WebSocketError::Lost`] when the connection ended without a close, and
    /// [`WebSocketError::MessageTooBig`] when a message passed the limit. After the error,
    /// it gives `None`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run(mut socket: Socket) -> Result<()> {
    /// while let Some(message) = socket.receive().await? {
    ///     let event: Value = message.json()?;
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn receive(&mut self) -> Result<Option<Message>, WebSocketError> {
        self.incoming.recv().await.transpose()
    }

    /// A copy that only sends, to use in another task while this one receives.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run(socket: Socket, audio: Vec<u8>) -> Result<()> {
    /// let sender = socket.sender();
    ///
    /// tokio::spawn(async move { sender.send_bytes(audio).await });
    /// # Ok(())
    /// # }
    /// ```
    pub fn sender(&self) -> SocketSender {
        self.sender.clone()
    }

    /// The protocol that the service chose among the ones of `protocols()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let socket = WebSocket::connect("wss://api.example.com/live")
    ///     .protocols(["v2", "v1"])
    ///     .await?;
    ///
    /// assert_eq!(socket.protocol(), Some("v2"));
    /// # Ok(())
    /// # }
    /// ```
    pub fn protocol(&self) -> Option<&str> {
        self.protocol.as_deref()
    }

    /// Close the connection with the code 1000, after what was already sent. It waits for
    /// the other side to answer, 5 seconds at most.
    ///
    /// # Errors
    ///
    /// None today: a connection that is already closed is not an error.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run(mut socket: Socket) -> Result<()> {
    /// socket.send("bye").await?;
    /// socket.close().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn close(&mut self) -> Result<(), WebSocketError> {
        self.close_with(CloseCode::Normal.into(), "").await
    }

    /// Close the connection with a code and a reason of your own, which the other side reads.
    ///
    /// # Errors
    ///
    /// [`WebSocketError::InvalidClose`] when the protocol does not allow the code, or when
    /// the reason has more than 123 bytes.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run(mut socket: Socket) -> Result<()> {
    /// socket.close_with(4001, "the session ended").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn close_with(&mut self, code: u16, reason: &str) -> Result<(), WebSocketError> {
        if !CloseCode::from(code).is_allowed() || reason.len() > MAX_REASON {
            return Err(WebSocketError::InvalidClose { code });
        }

        // Nobody receives while this waits, so a full queue must not hold the close.
        self.incoming.close();

        self.sender.close(code, reason).await;

        Ok(())
    }

    /// The code that the connection was closed with, or `None` while it is open. As in the
    /// browser, 1005 is a close without a code and 1006 a connection that was lost.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run(mut socket: Socket) -> Result<()> {
    /// while let Some(message) = socket.receive().await? {}
    ///
    /// if socket.close_code() != Some(1000) {
    ///     println!("closed: {:?}", socket.close_reason());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn close_code(&self) -> Option<u16> {
        self.sender.ending().map(|end| end.code)
    }

    /// The reason that came with the close, when there is one.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_websocket::prelude::*;
    /// # fn run(socket: Socket) {
    /// if let Some(reason) = socket.close_reason() {
    ///     println!("the service closed the connection: {reason}");
    /// }
    /// # }
    /// ```
    pub fn close_reason(&self) -> Option<String> {
        self.sender
            .ending()
            .map(|end| end.reason)
            .filter(|reason| !reason.is_empty())
    }
}

impl Debug for Socket {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Socket")
            .field("protocol", &self.protocol)
            .field("close_code", &self.close_code())
            .finish_non_exhaustive()
    }
}
