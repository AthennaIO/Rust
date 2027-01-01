use std::time::Duration;

use athenna_common::{Error, Exception};

use crate::Message;

/// What can go wrong with a WebSocket.
///
/// The URLs have no query and no password, and no error has the text of a message, as they
/// may have secrets.
///
/// # Examples
///
/// ```
/// use athenna_websocket::WebSocketError;
///
/// let error = WebSocketError::Closed { code: 1000 };
///
/// assert_eq!(error.to_string(), "the WebSocket is closed, with the code 1000");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum WebSocketError {
    /// The URL is not one of a WebSocket.
    #[error("the URL of the WebSocket is not valid: {reason}")]
    #[exception(
        code = "E_WEBSOCKET_URL",
        help = "Use a URL such as wss://api.example.com/live. A user and a password go in the header `Authorization`."
    )]
    InvalidUrl {
        /// What is wrong, without the URL itself.
        reason: String,
    },

    /// A header cannot be sent.
    #[error("the header `{name}` cannot be sent in the request of a WebSocket")]
    #[exception(
        code = "E_WEBSOCKET_HEADER",
        help = "Use a valid name and a value without line breaks. Athenna writes `Connection`, `Upgrade` and the `Sec-WebSocket-*` ones."
    )]
    InvalidHeader {
        /// The name of the header, never its value.
        name: String,
    },

    /// The service could not be reached, or it does not speak WebSocket.
    #[error("the connection to `{url}` failed: {reason}")]
    #[exception(status = 502, code = "E_WEBSOCKET_CONNECTION")]
    Connection {
        /// The URL, without its query.
        url: String,
        /// What happened.
        reason: String,
    },

    /// The connection did not open in time.
    #[error("the connection to `{url}` did not open in {timeout:?}")]
    #[exception(
        status = 504,
        code = "E_WEBSOCKET_TIMEOUT",
        help = "Try again, or raise the `connect_timeout()`."
    )]
    Timeout {
        /// The URL, without its query.
        url: String,
        /// The time it had.
        timeout: Duration,
    },

    /// The service answered with a status in place of opening the connection, as a 401.
    #[error("`{url}` refused the WebSocket with the status {status}")]
    #[exception(
        status = 502,
        code = "E_WEBSOCKET_REFUSED",
        help = "Read `status` and `body` inside the error. A 401 or a 403 is about the key or the token."
    )]
    Refused {
        /// The URL, without its query.
        url: String,
        /// The status, such as `401`.
        status: u16,
        /// What came of the body of the answer with the status. Its `{:?}` shows only the
        /// size, as some services repeat the key that they refused.
        body: Message,
    },

    /// The connection is already closed, so nothing else can be sent.
    #[error("the WebSocket is closed, with the code {code}")]
    #[exception(code = "E_WEBSOCKET_CLOSED", help = "Open another connection.")]
    Closed {
        /// The code it was closed with, `1006` when the connection was lost.
        code: u16,
    },

    /// The connection ended without a goodbye, as when the network fails.
    #[error("the WebSocket was lost: {reason}")]
    #[exception(
        status = 502,
        code = "E_WEBSOCKET_LOST",
        help = "Open another connection, and send again what was not answered."
    )]
    Lost {
        /// What happened.
        reason: String,
    },

    /// A message is bigger than the limit, so the connection was closed.
    #[error("a message of the WebSocket is bigger than {limit} bytes")]
    #[exception(
        code = "E_WEBSOCKET_MESSAGE_TOO_BIG",
        help = "Raise the `max_message_size()` if this size is expected."
    )]
    MessageTooBig {
        /// The limit, in bytes.
        limit: usize,
    },

    /// A message could not be read or written as asked.
    #[error("the message of the WebSocket is not valid: {reason}")]
    #[exception(code = "E_WEBSOCKET_MESSAGE")]
    InvalidMessage {
        /// What is wrong, without the message itself.
        reason: String,
    },

    /// The code or the reason of a close is not allowed.
    #[error("a WebSocket cannot be closed with the code {code} and this reason")]
    #[exception(
        code = "E_WEBSOCKET_CLOSE",
        help = "Use 1000, or a code of your own from 4000 to 4999, and a reason of at most 123 bytes."
    )]
    InvalidClose {
        /// The code that was given.
        code: u16,
    },
}
