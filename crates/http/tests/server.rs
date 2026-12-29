//! The server, through a real socket: its limits and how it stops.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Send a raw request and read the answer until the server closes the connection.
async fn raw(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

    stream.write_all(request.as_bytes()).await.unwrap();

    let mut answer = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut answer)).await;

    assert!(read.is_ok(), "the server did not close the connection");

    String::from_utf8_lossy(&answer).into_owned()
}

async fn listen() -> u16 {
    Server::listen()
        .host("127.0.0.1")
        .port(0)
        .await
        .unwrap()
        .port()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_answers_through_a_socket_and_stops() {
    Route::get("/orders/:id", async |ctx: Context| {
        ctx.response
            .send(json!({ "id": ctx.request.param::<u64>("id")? }))
    });

    let port = listen().await;
    let answer = raw(
        port,
        "GET /orders/7 HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n",
    )
    .await;

    assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
    assert!(answer.ends_with(r#"{"id":7}"#), "{answer}");
    assert!(Server::is_listening());
    assert_eq!(Server::get_port(), Some(port));
    assert_eq!(Server::get_host().as_deref(), Some("127.0.0.1"));

    let again = Server::listen()
        .host("127.0.0.1")
        .port(0)
        .await
        .unwrap_err();

    assert_eq!(again.code, "E_SERVER_LISTENING");

    Server::close().await;

    assert!(!Server::is_listening());
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_head_answer_has_no_body_on_the_wire() {
    Route::get("/orders", async |ctx: Context| {
        ctx.response.send(json!([1, 2, 3]))
    });

    let port = listen().await;
    let answer = raw(
        port,
        "HEAD /orders HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n",
    )
    .await;

    assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
    assert!(
        answer.to_lowercase().contains("content-length: 7\r\n"),
        "{answer}"
    );
    assert!(answer.ends_with("\r\n\r\n"), "{answer}");

    Server::close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_announced_bigger_than_the_limit_is_refused_without_reading_it() {
    Config::set("http.body_limit", 1024).unwrap();
    Route::post("/echo", async |ctx: Context| {
        ctx.response.send(ctx.request.body())
    });

    let port = listen().await;
    let answer = raw(
        port,
        "POST /echo HTTP/1.1\r\nHost: a\r\nContent-Type: application/json\r\nContent-Length: 900000000\r\n\r\n{",
    )
    .await;

    assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
    assert!(answer.contains("E_PAYLOAD_TOO_LARGE_ERROR"), "{answer}");

    Server::close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn too_many_headers_or_too_big_ones_answer_431() {
    Config::set("http.max_headers", 10).unwrap();
    Route::get("/", async |ctx: Context| ctx.response.send("ok"));

    let port = listen().await;
    let many: String = (0..20).map(|index| format!("X-{index}: a\r\n")).collect();
    let answer = raw(
        port,
        &format!("GET / HTTP/1.1\r\nHost: a\r\n{many}Connection: close\r\n\r\n"),
    )
    .await;

    assert!(answer.starts_with("HTTP/1.1 431"), "{answer}");

    let big = "a".repeat(20 * 1024);
    let answer = raw(
        port,
        &format!("GET / HTTP/1.1\r\nHost: a\r\nX-Big: {big}\r\nConnection: close\r\n\r\n"),
    )
    .await;

    assert!(answer.starts_with("HTTP/1.1 431"), "{answer}");

    Server::close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_sends_half_a_header_is_dropped() {
    Config::set("http.header_timeout", Duration::from_millis(300)).unwrap();
    Route::get("/", async |ctx: Context| ctx.response.send("ok"));

    let port = listen().await;
    let started = Instant::now();
    let answer = raw(port, "GET / HTTP/1.1\r\nHost: a\r\nX-Slow: ").await;

    assert!(!answer.contains("200 OK"), "{answer}");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );

    Server::close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn close_waits_for_a_request_only_until_the_timeout() {
    Config::set("http.shutdown_timeout", Duration::from_millis(300)).unwrap();
    Route::get("/slow", async |ctx: Context| {
        tokio::time::sleep(Duration::from_secs(30)).await;

        ctx.response.send("late")
    });

    let port = listen().await;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

    stream
        .write_all(b"GET /slow HTTP/1.1\r\nHost: a\r\n\r\n")
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;

    let started = Instant::now();

    Server::close().await;

    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

static FINISHED: AtomicUsize = AtomicUsize::new(0);

#[tokio::test(flavor = "multi_thread")]
async fn close_waits_for_the_terminators() {
    Route::get("/orders", async |ctx: Context| ctx.response.send("ok")).terminator(
        async |_: Context| {
            tokio::time::sleep(Duration::from_millis(300)).await;
            FINISHED.fetch_add(1, Ordering::SeqCst);

            Ok(())
        },
    );

    let port = listen().await;
    let answer = raw(
        port,
        "GET /orders HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n",
    )
    .await;

    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert_eq!(
        FINISHED.load(Ordering::SeqCst),
        0,
        "the client does not wait for it"
    );

    Server::close().await;

    assert_eq!(FINISHED.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_method_finishes_when_the_client_goes_away() {
    Route::get("/work", async |ctx: Context| {
        tokio::time::sleep(Duration::from_millis(200)).await;
        FINISHED.fetch_add(1, Ordering::SeqCst);

        ctx.response.send("done")
    })
    // The terminators run too, as the answer is dropped.
    .terminator(async |_: Context| {
        FINISHED.fetch_add(10, Ordering::SeqCst);

        Ok(())
    });

    let port = listen().await;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

    stream
        .write_all(b"GET /work HTTP/1.1\r\nHost: a\r\n\r\n")
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(500)).await;

    assert_eq!(FINISHED.load(Ordering::SeqCst), 11);

    Server::close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn listen_fails_with_the_mistakes_of_the_routes() {
    Route::get("/a/:id", async |ctx: Context| ctx.response.send("a"));
    Route::get("/a/:slug", async |ctx: Context| ctx.response.send("b"));

    let error = Server::listen()
        .host("127.0.0.1")
        .port(0)
        .await
        .unwrap_err();

    assert_eq!(error.code, "E_ROUTE_DEFINITION");
    assert!(!Server::is_listening());
}
