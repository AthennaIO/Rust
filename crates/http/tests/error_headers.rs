//! Every answer, also one of an error, has the headers of CORS, of helmet and its id.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::ExceptionHandler;
use athenna_http::prelude::*;

#[tokio::test]
async fn every_error_has_the_headers_of_cors_of_helmet_and_its_id() {
    Config::set("app.environment", "production").unwrap();
    Config::set("app.url", "https://example.com").unwrap();
    Config::set("http.cors.origins", vec!["https://shop.example.com"]).unwrap();
    Config::set("http.body_limit", 10).unwrap();
    Route::post("/orders", async |ctx: Context| ctx.response.send(()));
    Route::get("/limited", async |ctx: Context| ctx.response.send(()))
        .rate_limit(RateLimit::per_minute(1));
    Route::get("/slow", async |ctx: Context| {
        tokio::time::sleep(Duration::from_secs(5)).await;

        ctx.response.send(())
    })
    .timeout(Duration::from_millis(50));
    Route::get("/broken", async |_: Context| -> Result<Response> {
        Err(Exception::new("The database is down."))
    });

    let request = TestRequest::new();
    let send = |method: Method, url: &'static str, host: &'static str| {
        let pending = match method {
            Method::POST => request
                .post(url)
                .header("Content-Type", "text/plain")
                .payload("a".repeat(20)),
            _ => request.get(url),
        };

        pending
            .header("Host", host)
            .header("Origin", "https://shop.example.com")
    };

    request
        .get("/limited")
        .header("Host", "example.com")
        .await
        .assert_status_code(200);

    let answers = [
        (400, send(Method::GET, "/limited", "evil.example").await),
        (404, send(Method::GET, "/missing", "example.com").await),
        (413, send(Method::POST, "/orders", "example.com").await),
        (429, send(Method::GET, "/limited", "example.com").await),
        (503, send(Method::GET, "/slow", "example.com").await),
        (500, send(Method::GET, "/broken", "example.com").await),
    ];

    for (status, response) in answers {
        response.assert_status_code(status);

        assert_eq!(
            response.header("access-control-allow-origin"),
            Some("https://shop.example.com"),
            "CORS of the {status}"
        );
        assert_eq!(
            response.header("x-content-type-options"),
            Some("nosniff"),
            "helmet of the {status}"
        );
        assert!(
            response.header("x-request-id").is_some(),
            "the id of the {status}"
        );
    }
}

/// A handler of errors that writes an answer that cannot be sent.
struct Broken;

impl ExceptionHandler for Broken {
    async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
        ctx.response.header("X-Broken", "a\nb");

        ctx.response
            .status(500)
            .send(json!({ "message": "broken" }))
    }
}

#[tokio::test]
async fn the_plain_500_has_them_too() {
    Config::set("http.cors.origins", vec!["https://shop.example.com"]).unwrap();
    HttpKernel::register_exception_handler(Broken);
    Route::get("/broken", async |_: Context| -> Result<Response> {
        Err(Exception::new("The database is down."))
    });

    let response = TestRequest::new()
        .get("/broken")
        .header("Origin", "https://shop.example.com")
        .await;

    response.assert_status_code(500);
    assert_eq!(response.header("x-broken"), None);
    assert_eq!(
        response.header("access-control-allow-origin"),
        Some("https://shop.example.com")
    );
    assert_eq!(response.header("x-content-type-options"), Some("nosniff"));
    assert!(response.header("x-request-id").is_some());
}
