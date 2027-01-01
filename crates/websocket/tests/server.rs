//! The routes of WebSockets in a real server, in a port of this computer. One test, since
//! a process has one server.

#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_websocket::prelude::*;

static SAVED: AtomicBool = AtomicBool::new(false);

/// Repeat the messages, and work a little after the connection ends.
async fn repeat(_: Context, mut socket: Socket) -> Result<()> {
    while let Some(message) = socket.receive().await? {
        socket.send(message.text()?).await?;
    }

    tokio::time::sleep(Duration::from_millis(200)).await;
    SAVED.store(true, Ordering::SeqCst);

    Ok(())
}

/// Connect as soon as the server has a place.
async fn open(url: &str) -> Socket {
    for _ in 0..100 {
        if let Ok(socket) = WebSocket::connect(url).await {
            return socket;
        }

        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    WebSocket::connect(url).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_answers_websockets_and_says_goodbye() {
    Config::set("http.trusted_hosts", vec!["127.0.0.1"]).unwrap();
    Config::set("websocket.max_connections", 2).unwrap();
    Config::set("http.timeout", Duration::from_millis(300)).unwrap();
    WebSocket::route("/repeat", repeat);
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));

    let address = Server::listen().host("127.0.0.1").port(0).await.unwrap();
    let url = format!("ws://{address}/repeat");
    let mut one = WebSocket::connect(&url).await.unwrap();
    let mut two = WebSocket::connect(&url).await.unwrap();

    one.send("first").await.unwrap();
    assert_eq!(
        one.receive().await.unwrap().unwrap().text().unwrap(),
        "first"
    );

    let refused = WebSocket::connect(&url).await.unwrap_err();

    assert!(
        matches!(refused, WebSocketError::Refused { status: 503, .. }),
        "{refused:?}"
    );

    // The place of a connection that ended is free again.
    two.close().await.unwrap();

    let mut three = open(&url).await;

    // `http.timeout` is of the request, and not of the connection.
    tokio::time::sleep(Duration::from_millis(400)).await;
    one.send("x".repeat(60_000)).await.unwrap();
    assert_eq!(one.receive().await.unwrap().unwrap().bytes().len(), 60_000);

    SAVED.store(false, Ordering::SeqCst);

    let closing = tokio::spawn(Server::close());

    assert!(one.receive().await.unwrap().is_none());
    assert!(three.receive().await.unwrap().is_none());
    assert_eq!(one.close_code(), Some(1001));
    assert_eq!(three.close_code(), Some(1001));

    closing.await.unwrap();
    assert!(
        SAVED.load(Ordering::SeqCst),
        "the method ended before the server"
    );
}
