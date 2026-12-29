//! The fake of `HttpClient` in the tests, as `Mock.whenHttpRequest()` in Node.js.
#![cfg(all(feature = "http-client", feature = "testing"))]

// Only the server is used here.
#[allow(dead_code)]
mod support;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_common::{ClientRequest, CommonError, HttpClient, HttpClientBuilder, Method};
use support::server::Server;

fn fast(builder: HttpClientBuilder) -> HttpClientBuilder {
    builder.retry_strategy(|_, _, retry| match retry.computed_delay.is_zero() {
        true => Duration::ZERO,
        false => Duration::from_millis(1),
    })
}

#[tokio::test]
async fn a_pattern_answers_with_json_a_text_or_a_status() {
    HttpClient::fake()
        .with("example.com/users/*", json!({ "name": "Ana" }))
        .with("example.com/hello", "Hello")
        .with("example.com/created", 201);

    let user: Value = HttpClient::get("https://example.com/users/7")
        .await
        .unwrap()
        .json()
        .unwrap();
    let hello = HttpClient::get("https://example.com/hello").await.unwrap();
    let created = HttpClient::post("https://example.com/created")
        .await
        .unwrap();

    assert_eq!(user, json!({ "name": "Ana" }));
    assert_eq!(hello.text(), "Hello");
    assert_eq!(created.status_code, 201);
}

#[tokio::test]
async fn a_status_that_is_not_a_success_is_an_error_as_always() {
    HttpClient::fake().with(
        "example.com/pay",
        HttpClient::response()
            .status(402)
            .header("X-Reason", "card")
            .json(json!({ "error": "card_declined" })),
    );

    let error = HttpClient::post("https://example.com/pay")
        .await
        .unwrap_err();
    let CommonError::HttpStatus { response, .. } = error else {
        panic!("not a status error: {error:?}");
    };

    assert_eq!(response.status_code, 402);
    assert_eq!(response.headers["x-reason"], "card");
    assert_eq!(response.headers["content-type"], "application/json");
}

#[tokio::test]
async fn a_request_that_matches_no_pattern_goes_to_the_network() {
    let server = Server::start().await;
    let http = HttpClient::fake().with("example.com/*", 200);

    let echo = HttpClient::get(format!("{}/echo", server.url))
        .await
        .unwrap();

    assert_eq!(echo.status_code, 200);
    assert_eq!(server.hits("/echo"), 1);
    http.assert_sent_count(1);
}

#[tokio::test]
async fn the_first_pattern_that_matches_answers() {
    HttpClient::fake()
        .with("example.com/users/7", 404)
        .with("example.com/users/*", 200);

    let response = HttpClientBuilder::new()
        .throw_http_errors(false)
        .get("https://example.com/users/7")
        .await
        .unwrap();

    assert_eq!(response.status_code, 404);
}

#[tokio::test]
async fn a_sequence_answers_in_order_and_then_fails_or_uses_when_empty() {
    HttpClient::fake()
        .with(
            "example.com/a",
            HttpClient::sequence().push(json!(1)).push(json!(2)),
        )
        .with(
            "example.com/b",
            HttpClient::sequence().push(json!(1)).when_empty(json!(0)),
        );

    let get = |url: &'static str| async move { HttpClientBuilder::new().retry(0).get(url).await };

    assert_eq!(
        get("https://example.com/a")
            .await
            .unwrap()
            .json::<u8>()
            .unwrap(),
        1
    );
    assert_eq!(
        get("https://example.com/a")
            .await
            .unwrap()
            .json::<u8>()
            .unwrap(),
        2
    );
    assert!(matches!(
        get("https://example.com/a").await.unwrap_err(),
        CommonError::HttpRequest { .. }
    ));
    assert_eq!(
        get("https://example.com/b")
            .await
            .unwrap()
            .json::<u8>()
            .unwrap(),
        1
    );
    assert_eq!(
        get("https://example.com/b")
            .await
            .unwrap()
            .json::<u8>()
            .unwrap(),
        0
    );
    assert_eq!(
        get("https://example.com/b")
            .await
            .unwrap()
            .json::<u8>()
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn a_failed_connection_is_an_error_of_the_network_and_is_tried_again() {
    let http = HttpClient::fake().with("example.com/*", HttpClient::failed_connection());

    let error = fast(HttpClientBuilder::new())
        .get("https://example.com/users")
        .await
        .unwrap_err();
    let CommonError::HttpRequest { code, .. } = error else {
        panic!("not a network error: {error:?}");
    };

    assert_eq!(code, "ECONNREFUSED");
    http.assert_sent_count(3);
}

#[tokio::test]
async fn a_function_receives_the_request() {
    HttpClient::fake().with("example.com/token", |request: &ClientRequest| match request
        .headers
        .contains_key("authorization")
    {
        true => 200,
        false => 401,
    });

    let refused = HttpClientBuilder::new()
        .throw_http_errors(false)
        .get("https://example.com/token")
        .await
        .unwrap();
    let accepted = HttpClientBuilder::new()
        .header("authorization", "Bearer sentinel-7f3a")
        .get("https://example.com/token")
        .await
        .unwrap();

    assert_eq!(refused.status_code, 401);
    assert_eq!(accepted.status_code, 200);
}

#[tokio::test]
async fn the_hooks_run_with_a_fake_answer() {
    let http = HttpClient::fake().with("example.com/*", 200);

    HttpClientBuilder::new()
        .before_request(|request| {
            request
                .headers
                .insert("x-tenant".to_string(), "lima".to_string());
        })
        .get("https://example.com/users")
        .await
        .unwrap();

    http.assert_sent(|request| {
        request
            .headers
            .get("x-tenant")
            .is_some_and(|tenant| tenant == "lima")
    });
}

#[tokio::test]
async fn a_stream_receives_the_fake_body() {
    use tokio::io::AsyncReadExt as _;

    HttpClient::fake().with("example.com/file", "line one\nline two");

    let mut stream = HttpClientBuilder::new()
        .url("https://example.com/file")
        .stream()
        .await
        .unwrap();
    let mut text = String::new();

    stream.read_to_string(&mut text).await.unwrap();

    assert_eq!(text, "line one\nline two");
}

#[tokio::test]
async fn the_asserts_look_at_every_request_sent() {
    let http = HttpClient::fake().with("example.com/*", 200);

    http.assert_nothing_sent();

    HttpClientBuilder::new()
        .body(json!({ "name": "Ana" }))
        .post("https://example.com/users")
        .await
        .unwrap();

    http.assert_sent(|request| request.method == Method::POST && request.url.ends_with("/users"));
    http.assert_not_sent(|request| request.url.contains("/posts"));
    http.assert_sent_count(1);
    assert_eq!(http.sent()[0].url, "https://example.com/users");
}

#[tokio::test]
async fn a_failed_assert_shows_no_header_body_or_query() {
    let http = HttpClient::fake().with("example.com/*", 200);

    HttpClientBuilder::new()
        .header("authorization", "Bearer sentinel-7f3a")
        .body(json!({ "password": "sentinel-7f3a" }))
        .post("https://example.com/users?token=sentinel-7f3a")
        .await
        .unwrap();

    let failure = catch_unwind(AssertUnwindSafe(|| http.assert_sent_count(2))).unwrap_err();
    let message = failure.downcast_ref::<String>().unwrap();

    assert!(
        message.contains("request 1: POST https://example.com/users"),
        "{message}"
    );
    assert!(!message.contains("sentinel-7f3a"), "{message}");
}

#[tokio::test]
#[should_panic(expected = "no request sent matches\nNo request was sent.")]
async fn assert_sent_fails_without_a_request() {
    HttpClient::fake().assert_sent(|_| true);
}

#[tokio::test]
async fn restore_turns_the_fake_off() {
    let server = Server::start().await;
    let http = HttpClient::fake().with("127.0.0.1", 503);

    http.restore();

    let echo = HttpClient::get(format!("{}/echo", server.url))
        .await
        .unwrap();

    assert_eq!(echo.status_code, 200);
    assert!(http.sent().is_empty());
}

#[test]
#[should_panic(expected = "the status 42 is not valid")]
fn a_status_that_does_not_exist_fails_at_once() {
    let _ = HttpClient::response().status(42);
}

#[test]
#[should_panic(expected = "the value of the header `x-token` is not valid")]
fn a_header_that_cannot_be_sent_fails_without_its_value() {
    let _ = HttpClient::response().header("x-token", "sentinel\n7f3a");
}

#[tokio::test]
async fn a_pattern_of_the_host_matches_every_path() {
    let http = HttpClient::fake().with("example.com", 202);

    let home = HttpClient::get("https://example.com").await.unwrap();
    let users = HttpClient::get("https://example.com/users?page=2")
        .await
        .unwrap();

    assert_eq!(home.status_code, 202);
    assert_eq!(users.status_code, 202);
    http.assert_sent_count(2);
}
