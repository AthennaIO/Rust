//! How a connection opens, or why it does not.

#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use std::time::Duration;

use athenna_websocket::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::sleep;
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

use support::{SOON, connect, tcp};

#[tokio::test]
async fn sends_the_query_the_headers_and_the_protocols() {
    let (address, server) = tcp(async |stream| {
        let mut seen = Vec::new();
        #[allow(clippy::result_large_err)]
        let check = |request: &Request, mut response: Response| {
            let header = |name: &str| request.headers()[name].to_str().unwrap().to_string();

            seen.push(request.uri().to_string());
            seen.push(header("authorization"));
            seen.push(header("sec-websocket-protocol"));
            response
                .headers_mut()
                .insert("sec-websocket-protocol", "v1".parse().unwrap());
            Ok(response)
        };

        accept_hdr_async(stream, check).await.unwrap();
        seen
    })
    .await;
    let socket = WebSocket::connect(format!("ws://{address}/live?a=1#part"))
        .query("name", "Ana & João")
        .header("Authorization", "Bearer key")
        .protocols(["v2", "v1"])
        .await
        .unwrap();

    assert_eq!(socket.protocol(), Some("v1"));
    assert_eq!(
        server.await.unwrap(),
        ["/live?a=1&name=Ana+%26+Jo%C3%A3o", "Bearer key", "v2, v1"]
    );
}

#[tokio::test]
async fn a_refusal_has_the_status_and_the_body() {
    let (address, _server) = tcp(async |mut stream| {
        let mut request = [0; 2048];
        let _ = stream.read(&mut request).await.unwrap();
        let answer = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 7\r\n\r\nbad key";

        stream.write_all(answer.as_bytes()).await.unwrap();
    })
    .await;
    let error = connect(address).query("token", "s3cret").await.unwrap_err();

    assert!(!format!("{error} {error:?}").contains("s3cret"));
    assert!(!format!("{error:?}").contains("bad key"));
    assert_eq!(
        error,
        WebSocketError::Refused {
            url: format!("ws://{address}/live"),
            status: 401,
            body: "bad key".into(),
        }
    );
}

#[tokio::test]
async fn a_service_that_does_not_answer_is_a_timeout() {
    let (address, _server) = tcp(async |stream| {
        sleep(SOON).await;
        drop(stream);
    })
    .await;
    let error = connect(address)
        .connect_timeout(Duration::from_millis(50))
        .await
        .unwrap_err();

    assert!(matches!(error, WebSocketError::Timeout { .. }));
}

#[tokio::test]
async fn a_service_that_cannot_be_reached_is_an_error_without_the_query() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();

    drop(listener);

    let error = connect(address).query("token", "s3cret").await.unwrap_err();

    assert!(matches!(error, WebSocketError::Connection { .. }));
    assert!(!format!("{error} {error:?}").contains("s3cret"));
}

#[tokio::test]
async fn a_service_without_tls_does_not_open_a_secure_connection() {
    let (address, _server) = tcp(async |mut stream| {
        stream
            .write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n")
            .await
            .unwrap();
        sleep(Duration::from_millis(200)).await;
    })
    .await;
    let error = WebSocket::connect(format!("wss://{address}"))
        .await
        .unwrap_err();

    assert!(matches!(error, WebSocketError::Connection { .. }));
}

#[tokio::test]
async fn a_wrong_url_or_header_fails_before_the_network() {
    for url in [
        "https://a.com",
        "a.com/live",
        "wss://",
        "wss://ana:pass@a.com",
    ] {
        let error = WebSocket::connect(url).await.unwrap_err();

        assert!(matches!(error, WebSocketError::InvalidUrl { .. }), "{url}");
        assert!(!error.to_string().contains("pass@"));
    }

    for (name, value) in [
        ("Upgrade", "h2c"),
        ("Sec-WebSocket-Key", "a"),
        ("X-Key", "a\r\nX-Other: b"),
        ("bad name", "a"),
    ] {
        let error = WebSocket::connect("ws://127.0.0.1:1")
            .header(name, value)
            .await
            .unwrap_err();

        assert_eq!(
            error,
            WebSocketError::InvalidHeader {
                name: name.to_string()
            }
        );
    }
}
