//! Connect to WebSockets, and answer them in the routes of the application.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io).
//! [`WebSocket::connect()`] opens a connection to a service, as the live voice of an AI, and
//! gives a [`Socket`]. [`WebSocket::route()`] answers the connections of the browsers, with
//! the same [`Socket`]. Athenna answers the pings and notices a connection that died.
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

// Without the client and the server, nothing opens a connection.
#![cfg_attr(not(any(feature = "client", feature = "server")), allow(dead_code))]

// Only the channels of many servers use it.
#[cfg(all(feature = "redis", not(feature = "channels")))]
use athenna_cache as _;
// Only the messages of the channels are validated.
#[cfg(all(feature = "validator", not(feature = "channels")))]
use athenna_validator as _;

#[cfg(feature = "channels")]
mod channels;
#[cfg(feature = "client")]
mod connect;
#[cfg(feature = "client")]
mod dial;
mod engine;
mod error;
#[cfg(all(feature = "testing", feature = "client"))]
mod fake;
#[cfg(all(feature = "testing", feature = "client"))]
mod fake_answer;
mod message;
mod sender;
#[cfg(feature = "server")]
mod server;
mod socket;

#[cfg(feature = "channels")]
pub use channels::context::ChannelContext;
#[cfg(feature = "channels")]
pub use channels::join::{JoinAnswer, JoinHandler};
#[cfg(feature = "channels")]
pub use channels::member::Member;
#[cfg(feature = "channels")]
pub use channels::on::MessageHandler;
#[cfg(feature = "channels")]
pub use channels::route::ChannelRoute;
#[cfg(feature = "channels")]
pub use channels::send::ChannelSender;
#[cfg(all(feature = "testing", feature = "channels"))]
pub use channels::testing::{ChannelRequest, TestChannel};
#[cfg(feature = "client")]
pub use connect::PendingSocket;
pub use error::WebSocketError;
#[cfg(all(feature = "testing", feature = "client"))]
pub use fake::{FakeConnection, WebSocketFake};
#[cfg(all(feature = "testing", feature = "client"))]
pub use fake_answer::{FakeAnswer, IntoFakeAnswer};
pub use message::Message;
pub use sender::SocketSender;
#[cfg(feature = "server")]
pub use server::config::WebSocketConfig;
#[cfg(feature = "server")]
pub use server::handler::SocketHandler;
#[cfg(feature = "server")]
pub use server::route::SocketRoute;
#[cfg(all(feature = "testing", feature = "server"))]
pub use server::testing::{SocketRequest, TestSocket};
pub use socket::Socket;

/// Connect to the WebSockets of other services with `connect()`, and answer the ones of the
/// application with `route()`.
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

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    #[cfg(feature = "channels")]
    pub use crate::{ChannelContext, ChannelRoute, ChannelSender, Member};
    #[cfg(all(feature = "testing", feature = "channels"))]
    pub use crate::{ChannelRequest, TestChannel};
    pub use crate::{Socket, SocketSender, WebSocket, WebSocketError};
    #[cfg(all(feature = "testing", feature = "server"))]
    pub use crate::{SocketRequest, TestSocket};
    #[cfg(feature = "server")]
    pub use crate::{SocketRoute, WebSocketConfig};
}
