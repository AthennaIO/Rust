use std::fmt::{self, Debug, Formatter};
use std::future::Future;
#[cfg(all(feature = "testing", feature = "client"))]
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use tokio::sync::{mpsc, watch};

use crate::engine::LOST_CODE;
use crate::socket::Ending;
use crate::{Message, WebSocketError};

/// What the project gives to the task of the connection.
pub(crate) enum Outgoing {
    Message(Message),
    Close(u16, String),
}

/// The part of a [`Socket`](crate::Socket) that sends. Copying it is cheap, and every copy sends to the
/// same connection, which stays open while one of them exists.
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// async fn speak(sender: SocketSender, pieces: Vec<Vec<u8>>) -> Result<()> {
///     for piece in pieces {
///         sender.send_bytes(piece).await?;
///     }
///
///     Ok(())
/// }
/// ```
#[derive(Clone)]
pub struct SocketSender {
    outgoing: mpsc::Sender<Outgoing>,
    ending: watch::Receiver<Option<Ending>>,
    #[cfg(all(feature = "testing", feature = "client"))]
    sent: Option<Arc<Mutex<Vec<Message>>>>,
}

impl SocketSender {
    pub(crate) fn new(
        outgoing: mpsc::Sender<Outgoing>,
        ending: watch::Receiver<Option<Ending>>,
    ) -> Self {
        Self {
            outgoing,
            ending,
            #[cfg(all(feature = "testing", feature = "client"))]
            sent: None,
        }
    }

    /// Keep a copy of what is sent, for the asserts of the fake.
    #[cfg(all(feature = "testing", feature = "client"))]
    pub(crate) fn record(&mut self, sent: Arc<Mutex<Vec<Message>>>) {
        self.sent = Some(sent);
    }

    /// How the connection ended, or `None` while it is open.
    pub(crate) fn ending(&self) -> Option<Ending> {
        self.ending.borrow().clone()
    }

    /// Send without waiting. It is `false` when too many messages already wait.
    #[cfg(feature = "channels")]
    pub(crate) fn try_give(&self, message: Message) -> bool {
        // A connection that ended is not a slow one.
        !matches!(
            self.outgoing.try_send(Outgoing::Message(message)),
            Err(mpsc::error::TrySendError::Full(_))
        )
    }

    /// Close after what was already sent, and wait for the end.
    pub(crate) async fn close(&self, code: u16, reason: &str) {
        let close = Outgoing::Close(code, reason.to_string());

        if self.outgoing.send(close).await.is_ok() {
            self.ended().await;
        }
    }

    /// Send a value as JSON, or a text as it is. When 16 messages still wait for a slow
    /// connection, it waits until one of them leaves.
    ///
    /// It does not wait for the other side to receive the message.
    ///
    /// # Errors
    ///
    /// [`WebSocketError::Closed`] when the connection ended, and
    /// [`WebSocketError::InvalidMessage`] when the value cannot be written as JSON.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run(sender: SocketSender) -> Result<()> {
    /// sender.send(json!({ "type": "ping" })).await?;
    /// sender.send("a plain text").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn send(
        &self,
        value: impl Serialize,
    ) -> impl Future<Output = Result<(), WebSocketError>> + Send {
        let message = Message::encode(&value);

        async move { self.give(message?).await }
    }

    /// Send bytes as they are, in a binary message, as audio.
    ///
    /// # Errors
    ///
    /// [`WebSocketError::Closed`] when the connection ended.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run(sender: SocketSender) -> Result<()> {
    /// sender.send_bytes([0, 1, 2]).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn send_bytes(&self, bytes: impl Into<Vec<u8>>) -> Result<(), WebSocketError> {
        self.give(Message::from(bytes.into())).await
    }

    pub(crate) async fn give(&self, message: Message) -> Result<(), WebSocketError> {
        #[cfg(all(feature = "testing", feature = "client"))]
        let copy = message.clone();

        if self
            .outgoing
            .send(Outgoing::Message(message))
            .await
            .is_err()
        {
            return Err(WebSocketError::Closed {
                code: self.ended().await,
            });
        }

        #[cfg(all(feature = "testing", feature = "client"))]
        if let Some(sent) = &self.sent {
            sent.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(copy);
        }

        Ok(())
    }

    /// Wait for the end of the connection, and give its code.
    pub(crate) async fn ended(&self) -> u16 {
        let mut ending = self.ending.clone();

        ending
            .wait_for(Option::is_some)
            .await
            .ok()
            .and_then(|ending| ending.as_ref().map(|end| end.code))
            .unwrap_or(LOST_CODE)
    }
}

impl Debug for SocketSender {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SocketSender")
            .finish_non_exhaustive()
    }
}
