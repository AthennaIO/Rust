//! The server, through a real socket: its limits and how it stops.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use athenna_common::prelude::*;
use athenna_common::stream::StreamExt;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_http::sse::Event;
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
    // The requests go to any host, which only the environment `test` answers.
    Config::set("app.environment", "test").unwrap();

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

struct Held;

impl Drop for Held {
    fn drop(&mut self) {
        FINISHED.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_with_nothing_to_send_knows_that_the_client_went_away() {
    Route::get("/events", async |ctx: Context| {
        ctx.response
            .stream(async |stream| {
                // The closure stops where it waits, so only what it holds sees the end.
                let _held = Held;

                stream.send("first").await?;
                stream.closed().await;

                Ok(())
            })
            .await
    });

    let port = listen().await;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

    stream
        .write_all(b"GET /events HTTP/1.1\r\nHost: a\r\n\r\n")
        .await
        .unwrap();
    read_until(&mut stream, "first").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(FINISHED.load(Ordering::SeqCst), 0);

    drop(stream);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(FINISHED.load(Ordering::SeqCst), 1);

    Server::close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_requests_sent_together_have_two_answers() {
    Route::get("/orders/:id", async |ctx: Context| {
        tokio::time::sleep(Duration::from_millis(20)).await;

        ctx.response.send(ctx.request.param::<String>("id")?)
    });

    let port = listen().await;
    let answer = raw(
        port,
        "GET /orders/one HTTP/1.1\r\nHost: a\r\n\r\n\
         GET /orders/two HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n",
    )
    .await;

    assert!(answer.contains("one"), "{answer}");
    assert!(answer.ends_with("two"), "{answer}");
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

#[tokio::test]
async fn close_does_nothing_when_the_server_does_not_listen() {
    assert!(!Server::is_listening());

    Server::close().await;

    assert!(!Server::is_listening());
    assert_eq!(Server::get_port(), None);
}

/// Read from a socket until the text arrives.
async fn read_until(stream: &mut TcpStream, text: &str) -> String {
    let mut read = Vec::new();
    let mut piece = [0; 1024];

    let arrived = tokio::time::timeout(Duration::from_secs(5), async {
        while !String::from_utf8_lossy(&read).contains(text) {
            let size = stream.read(&mut piece).await.unwrap();

            assert!(size > 0, "the connection closed before {text:?}");
            read.extend_from_slice(&piece[..size]);
        }
    })
    .await;

    assert!(arrived.is_ok(), "{text:?} did not arrive");

    String::from_utf8_lossy(&read).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pieces_of_a_stream_arrive_as_they_are_made() {
    static GO: tokio::sync::Notify = tokio::sync::Notify::const_new();

    Route::get("/chat", async |ctx: Context| {
        ctx.response
            .stream(async |sender| {
                sender.send("first").await?;
                GO.notified().await;
                sender.send("second").await
            })
            .await
    });

    let port = listen().await;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

    stream
        .write_all(b"GET /chat HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();

    let head = read_until(&mut stream, "first").await.to_lowercase();

    assert!(head.contains("transfer-encoding: chunked"), "{head}");
    assert!(!head.contains("content-length"), "{head}");
    assert!(!head.contains("second"));

    GO.notify_one();

    let mut rest = Vec::new();

    stream.read_to_end(&mut rest).await.unwrap();
    assert!(String::from_utf8_lossy(&rest).contains("second"));

    Server::close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_leaves_stops_the_stream_and_the_terminators_run() {
    static SENT: AtomicUsize = AtomicUsize::new(0);
    static ENDED: AtomicUsize = AtomicUsize::new(0);

    Route::get("/clock", async |ctx: Context| {
        ctx.response
            .event_stream(async |sender| {
                for tick in 1.. {
                    sender.send(json!({ "tick": tick })).await?;
                    SENT.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }

                Ok(())
            })
            .await
    })
    .terminator(async |_: Context| {
        ENDED.fetch_add(1, Ordering::SeqCst);

        Ok(())
    });

    let port = listen().await;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

    stream
        .write_all(b"GET /clock HTTP/1.1\r\nHost: example.com\r\n\r\n")
        .await
        .unwrap();
    read_until(&mut stream, "\"tick\":2").await;
    drop(stream);

    tokio::time::sleep(Duration::from_millis(300)).await;

    let sent = SENT.load(Ordering::SeqCst);

    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(SENT.load(Ordering::SeqCst), sent, "the stream went on");
    assert_eq!(ENDED.load(Ordering::SeqCst), 1);

    Server::close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_server_ends_its_event_streams_at_once() {
    Route::get("/events", async |ctx: Context| {
        ctx.response
            .event_stream(async |sender| {
                sender.send("ready").await?;
                std::future::pending::<()>().await;

                Ok(())
            })
            .end_with(Event::new("end", "bye"))
            .await
    });
    Route::get("/text", async |ctx: Context| {
        ctx.response
            .stream(async |sender| sender.send("done").await)
            .await
    });

    let port = listen().await;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

    stream
        .write_all(b"GET /events HTTP/1.1\r\nHost: example.com\r\n\r\n")
        .await
        .unwrap();
    read_until(&mut stream, "data: ready").await;

    let started = Instant::now();

    Server::close().await;

    // Much less than `http.shutdown_timeout`, 10 seconds.
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );

    let mut rest = Vec::new();

    tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut rest))
        .await
        .unwrap()
        .unwrap();

    // Without its end event, so the browser reconnects.
    assert!(!String::from_utf8_lossy(&rest).contains("bye"));

    // A server that listens again answers streams as before.
    let port = listen().await;
    let answer = raw(
        port,
        "GET /text HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n",
    )
    .await;

    assert!(answer.contains("done"), "{answer}");

    Server::close().await;

    // After the close, an event stream of the same process is not cut.
    let response = TestRequest::new().get("/events").take_events(1).await;

    assert_eq!(response.events()[0]["data"], "ready");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_cut_by_an_error_never_ends_as_a_whole_answer() {
    Route::get("/orders", async |ctx: Context| {
        // The error comes later, so the pieces before it already left.
        let orders = athenna_common::stream::iter(1..=3).then(|id| async move {
            if id < 3 {
                return Ok(json!({ "id": id }));
            }

            tokio::time::sleep(Duration::from_millis(200)).await;

            Err(Exception::new("The database went away."))
        });

        ctx.response.try_json_stream(orders).await
    });

    let port = listen().await;
    let answer = raw(
        port,
        "GET /orders HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n",
    )
    .await;

    assert!(
        answer.ends_with("\r\n[\r\n8\r\n{\"id\":1}\r\n9\r\n,{\"id\":2}\r\n"),
        "{answer:?}"
    );
    assert!(!answer.contains(']'), "{answer}");
    // The last piece of a chunked body never arrives, so a client knows it was cut.
    assert!(!answer.ends_with("0\r\n\r\n"), "{answer:?}");

    Server::close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_that_fails_at_once_may_close_without_an_answer() {
    Route::get("/now", async |ctx: Context| {
        let orders = athenna_common::stream::iter(1..=3).map(|id| match id {
            3 => Err(Exception::new("The database went away.")),
            id => Ok(json!({ "id": id })),
        });

        ctx.response.try_json_stream(orders).await
    });

    let port = listen().await;
    let answer = raw(
        port,
        "GET /now HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n",
    )
    .await;

    // The pieces that had not left yet are lost, at times with the status, but a whole
    // answer never arrives.
    assert!(!answer.contains(']'), "{answer:?}");
    assert!(!answer.ends_with("0\r\n\r\n"), "{answer:?}");

    Server::close().await;
}
