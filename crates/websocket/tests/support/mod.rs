//! A real server, in a port of this computer.

#![allow(clippy::unwrap_used, dead_code, missing_docs)]

use std::future::Future;
use std::net::SocketAddr;
use std::time::Duration;

use athenna_websocket::PendingSocket;
use athenna_websocket::prelude::*;
use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::{WebSocketStream, accept_async};

pub type Server = WebSocketStream<TcpStream>;

pub const SOON: Duration = Duration::from_secs(2);

/// Accept one connection and give its TCP stream to the function.
pub async fn tcp<F, Fut, T>(serve: F) -> (SocketAddr, oneshot::Receiver<T>)
where
    F: FnOnce(TcpStream) -> Fut + Send + 'static,
    Fut: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (done, result) = oneshot::channel();

    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let _ = done.send(serve(stream).await);
    });

    (address, result)
}

/// Accept one WebSocket and connect to it.
pub async fn open<F, Fut, T>(serve: F) -> (Socket, oneshot::Receiver<T>)
where
    F: FnOnce(Server) -> Fut + Send + 'static,
    Fut: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let (address, result) =
        tcp(async move |stream| serve(accept_async(stream).await.unwrap()).await).await;

    (connect(address).await.unwrap(), result)
}

pub fn connect(address: SocketAddr) -> PendingSocket {
    WebSocket::connect(format!("ws://{address}/live"))
}

/// Read until the close, and give its code.
pub async fn close_code(mut server: Server) -> Option<u16> {
    while let Some(Ok(frame)) = server.next().await {
        if let Frame::Close(frame) = frame {
            // The answer to the close leaves with the flush.
            let _ = server.flush().await;
            return frame.map(|frame| frame.code.into());
        }
    }

    None
}

pub async fn echo(mut server: Server) {
    while let Some(Ok(frame)) = server.next().await {
        if frame.is_text() || frame.is_binary() {
            server.send(frame).await.unwrap();
        }
    }
}
