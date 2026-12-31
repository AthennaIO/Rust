//! The limits of a request: the size of its body, how fast it arrives and how long its
//! method takes.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn echo(ctx: Context) -> Result<Response> {
    ctx.response
        .send(json!({ "size": ctx.request.raw_body().len() }))
}

#[tokio::test]
async fn the_closest_body_limit_to_the_route_wins() {
    Route::group(|| {
        Route::post("/small", echo).body_limit(10);
        Route::post("/group", echo);
    })
    .body_limit(20);
    Route::post("/default", echo);
    Config::set("http.body_limit", 30).unwrap();

    let request = TestRequest::new();
    let body = |size: usize| "x".repeat(size);
    let send = |url: &'static str, size: usize| {
        request
            .post(url)
            .header("Content-Type", "text/plain")
            .payload(body(size))
    };

    send("/small", 10).await.assert_status_code(200);
    send("/small", 11)
        .await
        .assert_status_code(413)
        .assert_body_contains(json!({ "message": "The body is bigger than 10 bytes." }));
    send("/group", 20).await.assert_status_code(200);
    send("/group", 21).await.assert_status_code(413);
    send("/default", 30).await.assert_status_code(200);
    send("/default", 31).await.assert_status_code(413);
}

static FINISHED: AtomicUsize = AtomicUsize::new(0);

#[tokio::test]
async fn a_slow_method_answers_503_and_stops() {
    Route::get("/slow", async |ctx: Context| {
        sleep(1.seconds()).await;
        FINISHED.fetch_add(1, Ordering::SeqCst);

        ctx.response.send(json!({ "late": true }))
    })
    .timeout(50.milliseconds());

    let response = TestRequest::new().get("/slow").await;

    response
        .assert_status_code(503)
        .assert_body_contains(json!({
            "code": "E_TIMEOUT",
            "message": "The request took too long.",
        }));
    assert!(response.header("x-request-id").is_some());

    sleep(1.2.seconds()).await;

    assert_eq!(FINISHED.load(Ordering::SeqCst), 0, "the method stopped");
}

#[tokio::test]
async fn the_time_counts_the_middlewares_too_and_none_takes_it_away() {
    Config::set("http.timeout", 50.milliseconds()).unwrap();
    Route::get("/poll", async |ctx: Context| {
        sleep(100.milliseconds()).await;

        ctx.response.send(json!({ "events": [] }))
    })
    .timeout(None);
    Route::group(|| {
        Route::get("/guarded", async |ctx: Context| {
            ctx.response.send(json!({}))
        });
        Route::get("/own", async |ctx: Context| {
            sleep(100.milliseconds()).await;

            ctx.response.send(json!({}))
        })
        .timeout(1.seconds());
    })
    .middleware(async |_: Context| {
        sleep(100.milliseconds()).await;

        Ok(())
    })
    .timeout(80.milliseconds());

    let request = TestRequest::new();

    request.get("/poll").await.assert_status_code(200);
    request.get("/guarded").await.assert_status_code(503);
    request.get("/own").await.assert_status_code(200);
}

#[tokio::test]
async fn an_answer_given_before_the_time_stays() {
    Route::get("/answered", async |ctx: Context| {
        ctx.response.send(json!({ "ok": true }))
    })
    .middleware(async |ctx: Context| {
        ctx.next().await;
        sleep(200.milliseconds()).await;

        Ok(())
    })
    .timeout(50.milliseconds());

    TestRequest::new()
        .get("/answered")
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "ok": true }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_that_arrives_too_slowly_answers_408() {
    Config::set("app.environment", "test").unwrap();
    Config::set("http.body_timeout", 200.milliseconds()).unwrap();
    Route::post("/echo", echo);

    let address = Server::listen().host("127.0.0.1").port(0).await.unwrap();
    let mut stream = TcpStream::connect(address).await.unwrap();

    stream
        .write_all(b"POST /echo HTTP/1.1\r\nHost: a\r\nContent-Type: text/plain\r\nContent-Length: 10\r\n\r\nabc")
        .await
        .unwrap();

    let mut answer = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut answer)).await;
    let answer = String::from_utf8_lossy(&answer);

    assert!(read.is_ok(), "the server did not close the connection");
    assert!(answer.starts_with("HTTP/1.1 408"), "{answer}");
    assert!(answer.contains("The body arrived too slowly."), "{answer}");

    // A body that keeps arriving, even slowly, is read.
    let mut stream = TcpStream::connect(address).await.unwrap();

    stream
        .write_all(b"POST /echo HTTP/1.1\r\nHost: a\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\na")
        .await
        .unwrap();
    sleep(100.milliseconds()).await;
    stream.write_all(b"b").await.unwrap();

    let mut answer = Vec::new();

    stream.read_to_end(&mut answer).await.unwrap();

    let answer = String::from_utf8_lossy(&answer);

    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.ends_with(r#"{"size":2}"#), "{answer}");

    Server::close().await;
}
