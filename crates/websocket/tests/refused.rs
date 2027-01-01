//! The requests that never open a WebSocket.

#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_validator::prelude::*;
use athenna_websocket::prelude::*;

async fn nothing(_: Context, _: Socket) -> Result<()> {
    Ok(())
}

#[tokio::test]
async fn a_middleware_refuses_before_the_connection_opens() {
    WebSocket::route("/private", nothing)
        .middleware(async |_: Context| Err(UnauthorizedException::new("Who are you?")));

    let socket = TestRequest::new().get("/private").websocket().await;

    socket.assert_refused(401);
    socket
        .response()
        .assert_body_contains(json!({ "message": "Who are you?" }));
}

#[tokio::test]
async fn the_method_does_not_run_when_another_answer_leaves() {
    static RAN: AtomicBool = AtomicBool::new(false);

    WebSocket::route("/replaced", async |_: Context, _: Socket| {
        RAN.store(true, Ordering::SeqCst);

        Ok(())
    })
    .middleware(async |ctx: Context| {
        ctx.next().await;

        Err(Exception::new("after the method"))
    });

    let socket = TestRequest::new().get("/replaced").websocket().await;

    socket.assert_refused(500);

    for name in ["connection", "upgrade", "sec-websocket-accept"] {
        assert_eq!(socket.response().header(name), None, "{name}");
    }

    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!RAN.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_plain_request_is_told_to_use_a_websocket() {
    WebSocket::route("/plain", nothing);

    let response = TestRequest::new().get("/plain").await;

    response.assert_status_code(426);
    assert_eq!(response.header("upgrade"), Some("websocket"));
}

#[tokio::test]
async fn a_broken_request_is_refused() {
    WebSocket::route("/broken", nothing);

    for (version, key) in [("8", "dGhlIHNhbXBsZSBub25jZQ=="), ("13", "short")] {
        TestRequest::new()
            .get("/broken")
            .header("Connection", "keep-alive, Upgrade")
            .header("Upgrade", "WebSocket")
            .header("Sec-WebSocket-Version", version)
            .header("Sec-WebSocket-Key", key)
            .await
            .assert_status_code(400);
    }
}

#[tokio::test]
async fn a_connection_that_cannot_change_answers_501() {
    WebSocket::route("/fixed", nothing);

    // `TestRequest` without `.websocket()` has no connection to give, as AWS Lambda.
    TestRequest::new()
        .get("/fixed")
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
        .await
        .assert_status_code(501)
        .assert_body_contains(json!({ "code": "E_WEBSOCKET_NOT_SUPPORTED" }));
}

async fn open_from(path: &str, origin: &str) -> u16 {
    Config::set("http.trusted_hosts", vec!["app.example.com", "localhost"]).unwrap();

    TestRequest::new()
        .get(path)
        .header("Host", "app.example.com")
        .header("Origin", origin)
        .websocket()
        .await
        .response()
        .status()
}

#[tokio::test]
async fn only_the_pages_of_the_application_connect() {
    WebSocket::route("/own", nothing);

    // Behind a proxy with TLS, the application sees `http`.
    for origin in ["http://app.example.com", "https://APP.example.com"] {
        assert_eq!(open_from("/own", origin).await, 101, "{origin}");
    }

    for origin in [
        "https://evil.com",
        "https://app.example.com.evil.com",
        "https://app.example.com:8443",
        "https://example.com",
        "null",
    ] {
        assert_eq!(open_from("/own", origin).await, 403, "{origin}");
    }
}

#[tokio::test]
async fn a_route_lets_other_sites_in() {
    WebSocket::route("/others", nothing).origins(["https://*.partner.com"]);
    WebSocket::route("/any", nothing).origins(["*"]);

    assert_eq!(open_from("/others", "https://a.partner.com").await, 101);
    assert_eq!(open_from("/others", "http://a.partner.com").await, 403);
    assert_eq!(open_from("/others", "https://partner.com").await, 403);
    assert_eq!(open_from("/any", "https://other.com").await, 101);
}

#[derive(Debug, Validate)]
struct LineParams {
    id: u32,
}

#[derive(RouteSchema)]
struct ShowLine {
    params: LineParams,
}

#[tokio::test]
async fn a_wrong_parameter_answers_422_before_the_connection_opens() {
    WebSocket::route(
        "/typed/:id",
        async |ctx: Context<ShowLine>, socket: Socket| {
            socket.send(ctx.request.params().id).await?;

            Ok(())
        },
    );

    let request = TestRequest::new();

    request
        .get("/typed/one")
        .websocket()
        .await
        .assert_refused(422);
    request
        .get("/typed/7")
        .websocket()
        .await
        .assert_receives(7)
        .await;
}
