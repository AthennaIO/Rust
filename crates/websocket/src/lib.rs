//! Connect to WebSockets, send and receive messages.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io).
//! [`WebSocket::connect()`] opens a connection to a service, as the live voice of an AI, and
//! gives a [`Socket`]. Athenna answers the pings and notices a connection that died.
//!
//! ```no_run
//! use athenna_common::prelude::*;
//! use athenna_websocket::prelude::*;
//!
//! # async fn run() -> Result<()> {
//! let mut socket = WebSocket::connect("wss://api.example.com/live")
//!     .header("Authorization", "Bearer key")
//!     .await?;
//!
//! socket.send(json!({ "type": "start" })).await?;
//!
//! while let Some(message) = socket.receive().await? {
//!     println!("{}", message.text()?);
//! }
//! # Ok(())
//! # }
//! ```

mod connect;
mod dial;
mod engine;
mod error;
#[cfg(feature = "testing")]
mod fake;
#[cfg(feature = "testing")]
mod fake_answer;
mod message;
mod sender;
mod socket;

pub use connect::{PendingSocket, WebSocket};
pub use error::WebSocketError;
#[cfg(feature = "testing")]
pub use fake::{FakeConnection, WebSocketFake};
#[cfg(feature = "testing")]
pub use fake_answer::{FakeAnswer, IntoFakeAnswer};
pub use message::Message;
pub use sender::SocketSender;
pub use socket::Socket;

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{Socket, SocketSender, WebSocket, WebSocketError};
}
