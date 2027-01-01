use std::fmt::{self, Debug, Formatter};

use bytes::Bytes;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio_tungstenite::tungstenite::{Message as Frame, Utf8Bytes};

use crate::WebSocketError;

/// A message of a WebSocket: a text, as a JSON, or bytes, as audio.
///
/// Its `{:?}` shows only the type and the size, as a message may have personal data.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_websocket::Message;
///
/// let message = Message::from(json!({ "type": "ready" }));
/// let value: Value = message.json()?;
///
/// assert_eq!(value["type"], "ready");
/// # Ok::<(), Exception>(())
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct Message(Kind);

#[derive(Clone, PartialEq, Eq)]
enum Kind {
    Text(Utf8Bytes),
    Binary(Bytes),
}

impl Message {
    /// Write a value as a message: a text as it is, and any other value as JSON.
    pub(crate) fn encode(value: &impl Serialize) -> Result<Self, WebSocketError> {
        let json = serde_json::to_string(value).map_err(invalid)?;

        if json.starts_with('"') {
            return Ok(serde_json::from_str::<String>(&json)
                .map_err(invalid)?
                .into());
        }

        Ok(json.into())
    }

    /// Whether the message came as a text, and not as bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_websocket::Message;
    ///
    /// assert!(Message::from("hello").is_text());
    /// assert!(!Message::from(vec![1, 2, 3]).is_text());
    /// ```
    pub fn is_text(&self) -> bool {
        matches!(self.0, Kind::Text(_))
    }

    /// The text of the message. Bytes are read as UTF-8, as some services send text so.
    ///
    /// # Errors
    ///
    /// [`WebSocketError::InvalidMessage`] when the bytes are not a text.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_websocket::Message;
    ///
    /// assert_eq!(Message::from("hello").text()?, "hello");
    /// # Ok::<(), athenna_websocket::WebSocketError>(())
    /// ```
    pub fn text(&self) -> Result<&str, WebSocketError> {
        match &self.0 {
            Kind::Text(text) => Ok(text.as_str()),
            Kind::Binary(bytes) => std::str::from_utf8(bytes).map_err(invalid),
        }
    }

    /// The bytes of the message, as audio. A text gives its UTF-8 bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_websocket::Message;
    ///
    /// assert_eq!(Message::from(vec![1, 2, 3]).bytes(), [1, 2, 3]);
    /// ```
    pub fn bytes(&self) -> &[u8] {
        match &self.0 {
            Kind::Text(text) => text.as_str().as_bytes(),
            Kind::Binary(bytes) => bytes,
        }
    }

    /// Read the JSON of the message as a type of your own.
    ///
    /// # Errors
    ///
    /// [`WebSocketError::InvalidMessage`] when it is not a JSON, or not one of this type.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_websocket::Message;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// #[serde(tag = "type", rename_all = "snake_case")]
    /// enum Event {
    ///     Started,
    ///     Text { text: String },
    /// }
    ///
    /// let message = Message::from(json!({ "type": "text", "text": "Good morning" }));
    ///
    /// if let Event::Text { text } = message.json()? {
    ///     assert_eq!(text, "Good morning");
    /// }
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, WebSocketError> {
        serde_json::from_slice(self.bytes()).map_err(|error| WebSocketError::InvalidMessage {
            reason: unquoted(&error),
        })
    }

    /// The message of a frame, or `None` for a frame of the protocol, as a ping.
    pub(crate) fn from_frame(frame: Frame) -> Option<Self> {
        match frame {
            Frame::Text(text) => Some(Self(Kind::Text(text))),
            Frame::Binary(bytes) => Some(Self(Kind::Binary(bytes))),
            _ => None,
        }
    }

    pub(crate) fn into_frame(self) -> Frame {
        match self.0 {
            Kind::Text(text) => Frame::Text(text),
            Kind::Binary(bytes) => Frame::Binary(bytes),
        }
    }
}

fn invalid(error: impl std::error::Error) -> WebSocketError {
    WebSocketError::InvalidMessage {
        reason: error.to_string(),
    }
}

/// Where the JSON is wrong. The text of serde may repeat a value of the message.
fn unquoted(error: &serde_json::Error) -> String {
    let problem = if error.is_data() {
        "the JSON does not have the expected fields"
    } else {
        "it is not a JSON"
    };

    format!(
        "{problem}, at line {} column {}",
        error.line(),
        error.column()
    )
}

impl Debug for Message {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let kind = if self.is_text() { "Text" } else { "Binary" };

        write!(formatter, "{kind}({} bytes)", self.bytes().len())
    }
}

impl From<&str> for Message {
    fn from(text: &str) -> Self {
        Self(Kind::Text(text.into()))
    }
}

impl From<String> for Message {
    fn from(text: String) -> Self {
        Self(Kind::Text(text.into()))
    }
}

impl From<Value> for Message {
    fn from(value: Value) -> Self {
        match value {
            Value::String(text) => text.into(),
            value => value.to_string().into(),
        }
    }
}

impl From<Vec<u8>> for Message {
    fn from(bytes: Vec<u8>) -> Self {
        Self(Kind::Binary(bytes.into()))
    }
}
