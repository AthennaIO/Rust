//! The routes with `.stream_body()`, whose method reads the body in pieces.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn count(ctx: Context) -> Result<Response> {
    let mut body = ctx.request.stream()?;
    let mut size = 0;

    while let Some(chunk) = body.chunk().await? {
        size += chunk.len();
    }

    ctx.response.send(json!({
        "size": size,
        "body": ctx.request.body(),
        "raw": ctx.request.raw_body().len(),
    }))
}

#[tokio::test]
async fn a_route_reads_its_body_in_pieces_without_the_limit_of_memory() {
    Config::set("http.body_limit", 1024).unwrap();
    Route::put("/backups", count).stream_body();

    TestRequest::new()
        .put("/backups")
        .header("Content-Type", "application/json")
        .payload("a".repeat(3 * 1024 * 1024))
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "size": 3 * 1024 * 1024, "body": {}, "raw": 0 }));
}

#[tokio::test]
async fn the_body_is_taken_once_and_only_from_a_route_that_streams() {
    Route::put("/read", count);
    Route::put("/twice", async |ctx: Context| {
        ctx.request.stream()?;
        ctx.request.stream()?;

        ctx.response.send(())
    })
    .stream_body();

    let request = TestRequest::new();

    request
        .put("/read")
        .header("Content-Type", "text/plain")
        .payload("a")
        .await
        .assert_status_code(500)
        .assert_body_contains(json!({
            "message": "The route read its body before the middlewares. Give it `.stream_body()` to read it with `stream()`."
        }));
    request
        .put("/twice")
        .payload("a")
        .await
        .assert_status_code(500)
        .assert_body_contains(json!({ "message": "The body was already taken by `stream()`." }));
}

#[tokio::test]
async fn a_body_bigger_than_the_limit_answers_413_before_the_method() {
    Route::put("/backups", count).stream_body().upload_limit(10);

    TestRequest::new()
        .put("/backups")
        .payload("a".repeat(11))
        .await
        .assert_status_code(413);
}

/// Send a request with a chunked body to the server, and read its answer.
async fn chunked(address: std::net::SocketAddr, path: &str, chunks: &[&str]) -> String {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let mut request =
        format!("PUT {path} HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n");

    for chunk in chunks {
        request.push_str(&format!("{:x}\r\n{chunk}\r\n", chunk.len()));
    }

    request.push_str("0\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();

    read_answer(&mut stream).await
}

/// The head and the start of an answer, or what arrived in 5 seconds.
async fn read_answer(stream: &mut TcpStream) -> String {
    let mut answer = vec![0; 4096];
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut answer))
        .await
        .unwrap()
        .unwrap();

    String::from_utf8_lossy(&answer[..read]).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chunked_body_past_the_limit_answers_413_in_the_middle() {
    Config::set("app.environment", "test").unwrap();
    Route::put("/backups", count).stream_body().upload_limit(10);

    let address = Server::listen().host("127.0.0.1").port(0).await.unwrap();
    let answer = chunked(address, "/backups", &["aaaaaa", "aaaaaa"]).await;

    assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
}

#[cfg(feature = "storage")]
#[tokio::test(flavor = "multi_thread")]
async fn a_body_that_goes_to_a_disk_keeps_its_413() {
    use athenna_storage::{DiskConfig, Storage};

    Config::set("app.environment", "test").unwrap();
    Config::set("storage.disks.backups", DiskConfig::fake()).unwrap();
    Route::put("/backups/:name", async |ctx: Context| {
        let name: String = ctx.request.param("name")?;

        Storage::disk("backups")?
            .put_stream(&name, ctx.request.stream()?)
            .await?;

        ctx.response.status(201).send(())
    })
    .stream_body()
    .upload_limit(10);

    let address = Server::listen().host("127.0.0.1").port(0).await.unwrap();
    let answer = chunked(address, "/backups/a.txt", &["aaaa", "aaaa"]).await;

    assert!(answer.starts_with("HTTP/1.1 201"), "{answer}");
    assert_eq!(
        Storage::disk("backups")
            .unwrap()
            .get_buffer("a.txt")
            .await
            .unwrap(),
        "aaaaaaaa".as_bytes()
    );

    // The storage fails as its stream stopped, and the answer says why it stopped.
    let answer = chunked(address, "/backups/b.txt", &["aaaaaa", "aaaaaa"]).await;

    assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_method_that_never_reads_the_body_still_answers() {
    Config::set("app.environment", "test").unwrap();
    Route::put("/backups", async |ctx: Context| {
        ctx.response.status(202).send(())
    })
    .stream_body();

    let address = Server::listen().host("127.0.0.1").port(0).await.unwrap();
    let mut stream = TcpStream::connect(address).await.unwrap();
    let head = "PUT /backups HTTP/1.1\r\nHost: a\r\nContent-Length: 1000000\r\n\r\n";

    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(&[7u8; 1024]).await.unwrap();

    let answer = read_answer(&mut stream).await;

    assert!(answer.starts_with("HTTP/1.1 202"), "{answer}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_time_of_the_method_counts_the_body_it_reads() {
    Config::set("app.environment", "test").unwrap();
    Route::put("/short", count)
        .stream_body()
        .timeout(Duration::from_millis(200));
    Route::put("/long", count).stream_body().timeout(None);

    let address = Server::listen().host("127.0.0.1").port(0).await.unwrap();

    for (path, status) in [("/short", "503"), ("/long", "200")] {
        let mut stream = TcpStream::connect(address).await.unwrap();
        let head = format!("PUT {path} HTTP/1.1\r\nHost: a\r\nContent-Length: 8\r\n\r\naaaa");

        stream.write_all(head.as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        // The first answer may come before the rest of the body.
        let _ = stream.write_all(b"aaaa").await;

        let answer = read_answer(&mut stream).await;

        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status}")),
            "{answer}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_middleware_that_refuses_the_request_answers_while_the_body_arrives() {
    Config::set("app.environment", "test").unwrap();
    Route::put("/backups", count)
        .stream_body()
        .middleware(async |_: Context| Err(ForbiddenException::new("No.")));

    let address = Server::listen().host("127.0.0.1").port(0).await.unwrap();
    let mut stream = TcpStream::connect(address).await.unwrap();
    let head = "PUT /backups HTTP/1.1\r\nHost: a\r\nContent-Length: 1000000\r\n\r\n";

    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(&[7u8; 1024]).await.unwrap();

    let answer = read_answer(&mut stream).await;

    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
}
