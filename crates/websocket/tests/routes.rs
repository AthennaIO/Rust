//! The routes of WebSockets, with `TestRequest`, in memory.

#![allow(clippy::unwrap_used, clippy::missing_errors_doc, missing_docs)]

use std::sync::atomic::{AtomicBool, Ordering};

use athenna_common::prelude::*;
use athenna_http::prelude::*;
use athenna_websocket::prelude::*;

#[path = "support/handler.rs"]
mod handler;

use handler::{keep_errors, was_reported};

#[controller]
pub struct LineSocket;

impl LineSocket {
    pub async fn live(&self, ctx: Context, mut socket: Socket) -> Result<()> {
        let id: u64 = ctx.request.param("id")?;

        socket
            .send(json!({ "line": id, "url": Route::url("lines.live", json!({ "id": id }))? }))
            .await?;

        while let Some(message) = socket.receive().await? {
            socket.send(message.json::<Value>()?).await?;
        }

        Ok(())
    }
}

async fn echo(_: Context, mut socket: Socket) -> Result<()> {
    while let Some(message) = socket.receive().await? {
        socket.send_bytes(message.bytes()).await?;
    }

    Ok(())
}

#[tokio::test]
async fn a_method_of_a_controller_talks_with_the_client() {
    Route::group(|| {
        WebSocket::route("/lines/:id/live", LineSocket::live).name("lines.live");
    })
    .prefix("/v1");

    let mut socket = TestRequest::new().get("/v1/lines/7/live").websocket().await;

    socket
        .assert_receives(json!({ "line": 7, "url": "http://localhost/v1/lines/7/live" }))
        .await;
    socket.send(json!({ "ok": true })).await.unwrap();
    socket.assert_receives(json!({ "ok": true })).await;
    socket.close().await.unwrap();
}

#[tokio::test]
async fn the_connection_closes_with_1000_when_the_method_returns() {
    WebSocket::route("/short", async |_: Context, socket: Socket| {
        socket.send("bye").await?;

        Ok(())
    });

    let mut socket = TestRequest::new().get("/short").websocket().await;

    socket.assert_receives("bye").await;
    socket.assert_closed(1000).await;
}

#[tokio::test]
async fn an_error_closes_with_1011_and_only_the_handler_of_errors_knows_it() {
    keep_errors();
    WebSocket::route("/fails", async |_: Context, _: Socket| {
        Err(Exception::new("the secret of the failure"))
    });

    let mut socket = TestRequest::new().get("/fails").websocket().await;

    socket.assert_closed(1011).await;
    assert_eq!(socket.close_reason(), None);
    assert!(was_reported("the secret of the failure").await);
}

#[tokio::test]
async fn a_panic_closes_with_1011_too() {
    keep_errors();
    WebSocket::route("/panics", async |_: Context, _: Socket| {
        assert!(std::hint::black_box(false), "the panic of a socket");

        Ok(())
    });

    let mut socket = TestRequest::new().get("/panics").websocket().await;

    socket.assert_closed(1011).await;
    assert!(was_reported("the panic of a socket").await);
}

#[tokio::test]
async fn a_message_that_the_method_cannot_read_is_an_error_as_any_other() {
    keep_errors();
    WebSocket::route("/typed", async |_: Context, mut socket: Socket| {
        while let Some(message) = socket.receive().await? {
            message.json::<Value>()?;
        }

        Ok(())
    });

    let mut socket = TestRequest::new().get("/typed").websocket().await;

    socket.send("not json").await.unwrap();
    socket.assert_closed(1011).await;
    assert!(was_reported("the message of the WebSocket is not valid").await);
}

#[tokio::test]
async fn a_client_that_goes_away_is_not_an_error_of_the_application() {
    keep_errors();

    static ENDED: AtomicBool = AtomicBool::new(false);

    WebSocket::route("/gone", async |_: Context, mut socket: Socket| {
        let result = socket.receive().await;

        ENDED.store(result.is_err(), Ordering::SeqCst);
        result?;

        Ok(())
    });

    let request = TestRequest::new()
        .get("/gone")
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==");
    let (_, connection) = athenna_http::__private::upgrade::open(request).await;

    // Without the goodbye of the protocol.
    drop(connection);

    assert!(!was_reported("the WebSocket was lost").await);
    assert!(ENDED.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_message_past_the_limit_closes_with_1009() {
    WebSocket::route("/small", echo).max_message_size(10);

    let mut socket = TestRequest::new().get("/small").websocket().await;

    socket.send("12345").await.unwrap();
    assert_eq!(
        socket.receive().await.unwrap().unwrap().bytes(),
        b"12345".as_slice()
    );
    socket.send("12345678901").await.unwrap();
    socket.assert_closed(1009).await;
}

#[tokio::test]
async fn the_route_chooses_its_preferred_protocol() {
    WebSocket::route("/spoken", echo).protocols(["v2", "v1"]);

    let open = async |offered: &str| {
        TestRequest::new()
            .get("/spoken")
            .header("Sec-WebSocket-Protocol", offered)
            .websocket()
            .await
    };

    assert_eq!(open("v1, v2").await.protocol(), Some("v2"));
    assert_eq!(open("v1").await.protocol(), Some("v1"));
    assert_eq!(open("other").await.protocol(), None);
}

#[tokio::test]
async fn the_route_is_listed_as_ws_and_is_not_in_the_document() {
    WebSocket::route("/listed", LineSocket::live).middleware("session");

    let route = Route::list()
        .into_iter()
        .find(|route| route.url == "/listed")
        .unwrap();

    assert_eq!(route.methods, ["WS"]);
    assert_eq!(route.handler, "LineSocket::live");
    assert_eq!(
        route.middlewares.middlewares,
        ["WebSocketHandshake", "session"]
    );
    assert!(Server::get_swagger()["paths"].get("/listed").is_none());
}
