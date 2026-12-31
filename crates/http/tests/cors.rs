//! Cross-origin requests, in `http.cors`.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;

fn orders() {
    Route::get("/api/orders", async |ctx: Context| {
        ctx.response.send(json!([]))
    });
    Route::get("/web", async |ctx: Context| ctx.response.send(json!([])));
    Route::get("/api/fails", async |_: Context| -> Result<Response> {
        Err(Exception::new("the database is down"))
    });
}

#[tokio::test]
async fn without_origins_no_other_site_may_call() {
    orders();

    let response = TestRequest::new()
        .get("/api/orders")
        .header("Origin", "https://app.example.com")
        .await;

    response.assert_status_code(200);
    assert_eq!(response.header("access-control-allow-origin"), None);
    assert_eq!(response.header("vary"), None);

    // A preflight reaches the routes, which have no `OPTIONS /api/orders`.
    TestRequest::new()
        .options("/api/orders")
        .header("Origin", "https://app.example.com")
        .header("Access-Control-Request-Method", "GET")
        .await
        .assert_status_code(404);
}

#[tokio::test]
async fn a_star_lets_any_site_call() {
    Config::set("http.cors.origins", vec!["*"]).unwrap();
    Config::set("http.cors.exposed_headers", vec!["X-Total"]).unwrap();
    orders();

    let response = TestRequest::new()
        .get("/api/orders")
        .header("Origin", "https://any.example.net")
        .await;

    assert_eq!(response.header("access-control-allow-origin"), Some("*"));
    assert_eq!(
        response.header("access-control-expose-headers"),
        Some("X-Total")
    );
    assert_eq!(response.header("access-control-allow-credentials"), None);
    assert_eq!(response.header("vary"), None);

    // A request without `Origin` is not cross-origin.
    let same = TestRequest::new().get("/api/orders").await;

    assert_eq!(same.header("access-control-allow-origin"), None);
}

#[tokio::test]
async fn a_list_of_origins_answers_each_one_with_itself() {
    Config::set(
        "http.cors.origins",
        vec!["https://app.example.com", "https://*.example.org"],
    )
    .unwrap();
    Config::set(
        "http.cors.origin_patterns",
        vec![r"https://pr-\d+\.preview\.example\.dev"],
    )
    .unwrap();
    Config::set("http.cors.credentials", true).unwrap();
    orders();

    let request = TestRequest::new();
    let call = |origin: &'static str| request.get("/api/orders").header("Origin", origin);

    for origin in [
        "https://app.example.com",
        "https://shop.example.org",
        "https://pr-42.preview.example.dev",
    ] {
        let response = call(origin).await;

        assert_eq!(response.header("access-control-allow-origin"), Some(origin));
        assert_eq!(
            response.header("access-control-allow-credentials"),
            Some("true")
        );
        assert_eq!(response.header("vary"), Some("Origin"));
    }

    for origin in [
        "https://evil.example",
        "https://example.org",
        "https://badexample.org",
        "https://shop.example.org.evil.example",
        "https://pr-42.preview.example.dev.evil.example",
        "http://app.example.com",
    ] {
        let response = call(origin).await;

        assert_eq!(
            response.header("access-control-allow-origin"),
            None,
            "{origin}"
        );
        assert_eq!(response.header("vary"), Some("Origin"));
    }
}

#[tokio::test]
async fn credentials_with_a_star_answer_the_origin_of_the_request() {
    Config::set("http.cors.origins", vec!["*"]).unwrap();
    Config::set("http.cors.credentials", true).unwrap();
    orders();

    let response = TestRequest::new()
        .get("/api/orders")
        .header("Origin", "https://app.example.com")
        .await;

    assert_eq!(
        response.header("access-control-allow-origin"),
        Some("https://app.example.com")
    );
    assert_eq!(response.header("vary"), Some("Origin"));
}

#[tokio::test]
async fn a_preflight_is_answered_before_the_routes_and_their_middlewares() {
    Config::set("http.cors.origins", vec!["https://app.example.com"]).unwrap();
    Config::set("http.cors.max_age", 10.minutes()).unwrap();
    Server::middleware(async |_: Context| -> Result<()> {
        Err(UnauthorizedException::new("Log in first."))
    });
    orders();

    let response = TestRequest::new()
        .options("/api/orders")
        .header("Origin", "https://app.example.com")
        .header("Access-Control-Request-Method", "PATCH")
        .header(
            "Access-Control-Request-Headers",
            "authorization, content-type",
        )
        .await;

    response.assert_status_code(204);
    assert_eq!(
        response.header("access-control-allow-origin"),
        Some("https://app.example.com")
    );
    assert_eq!(
        response.header("access-control-allow-methods"),
        Some("PATCH")
    );
    assert_eq!(
        response.header("access-control-allow-headers"),
        Some("authorization, content-type")
    );
    assert_eq!(response.header("access-control-max-age"), Some("600"));
    assert_eq!(
        response.header("vary"),
        Some("Origin, Access-Control-Request-Headers")
    );
    assert!(response.header("x-request-id").is_some());

    // The other requests still pass through the middleware.
    TestRequest::new()
        .get("/api/orders")
        .header("Origin", "https://app.example.com")
        .await
        .assert_status_code(401)
        .assert_header_contains(
            json!({ "access-control-allow-origin": "https://app.example.com" }),
        );
}

#[tokio::test]
async fn the_lists_of_methods_and_headers_are_sent_as_they_are() {
    Config::set("http.cors.origins", vec!["*"]).unwrap();
    Config::set("http.cors.methods", vec!["GET", "POST"]).unwrap();
    Config::set("http.cors.allowed_headers", vec!["Content-Type"]).unwrap();
    orders();

    let response = TestRequest::new()
        .options("/api/orders")
        .header("Origin", "https://app.example.com")
        .header("Access-Control-Request-Method", "DELETE")
        .await;

    assert_eq!(
        response.header("access-control-allow-methods"),
        Some("GET, POST")
    );
    assert_eq!(
        response.header("access-control-allow-headers"),
        Some("Content-Type")
    );
    assert_eq!(response.header("access-control-max-age"), None);
}

#[tokio::test]
async fn only_the_paths_of_the_list_answer_cors() {
    Config::set("http.cors.origins", vec!["*"]).unwrap();
    Config::set("http.cors.paths", vec!["api/*"]).unwrap();
    orders();

    let request = TestRequest::new();
    let api = request
        .get("/api/orders")
        .header("Origin", "https://app.example.com")
        .await;
    let web = request
        .get("/web")
        .header("Origin", "https://app.example.com")
        .await;

    assert_eq!(api.header("access-control-allow-origin"), Some("*"));
    assert_eq!(web.header("access-control-allow-origin"), None);

    // A preflight out of the paths goes to the routes, which have no `OPTIONS /web`.
    request
        .options("/web")
        .header("Origin", "https://app.example.com")
        .header("Access-Control-Request-Method", "GET")
        .await
        .assert_status_code(404);
}

#[tokio::test]
async fn errors_carry_the_headers_too_so_the_page_sees_them() {
    Config::set("http.cors.origins", vec!["*"]).unwrap();
    orders();

    let request = TestRequest::new();

    for (url, status) in [("/api/fails", 500), ("/api/missing", 404)] {
        let response = request
            .get(url)
            .header("Origin", "https://app.example.com")
            .await;

        response.assert_status_code(status);
        assert_eq!(
            response.header("access-control-allow-origin"),
            Some("*"),
            "{url}"
        );
    }
}

#[tokio::test]
async fn off_sends_nothing() {
    Config::set("http.cors.origins", vec!["*"]).unwrap();
    Config::set("http.cors.enabled", false).unwrap();
    orders();

    let response = TestRequest::new()
        .get("/api/orders")
        .header("Origin", "https://app.example.com")
        .await;

    assert_eq!(response.header("access-control-allow-origin"), None);
}
