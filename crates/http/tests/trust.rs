//! The trusted proxies, the trusted hosts and the id of each request.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;

fn who() {
    Route::get("/who", async |ctx: Context| {
        ctx.response.send(json!({
            "ip": ctx.request.ip(),
            "protocol": ctx.request.protocol(),
            "hostname": ctx.request.hostname(),
            "port": ctx.request.port(),
            "forwarded": ctx.request.header("X-Forwarded-For"),
            "host": ctx.request.header("X-Forwarded-Host"),
        }))
    });
}

#[tokio::test]
async fn the_forwarded_headers_of_a_proxy_that_is_not_trusted_are_removed() {
    who();

    let response = TestRequest::new()
        .get("/who")
        .remote_address("198.51.100.20")
        .header("X-Forwarded-For", "203.0.113.7")
        .header("X-Forwarded-Proto", "https")
        .header("X-Forwarded-Host", "example.com")
        .await;

    response.assert_body_deep_equal(json!({
        "ip": "198.51.100.20",
        "protocol": "http",
        "hostname": "localhost",
        "port": 80,
        "forwarded": null,
        "host": null,
    }));
}

#[tokio::test]
async fn a_trusted_proxy_says_who_the_client_is() {
    Config::set("app.environment", "test").unwrap();
    Config::set("http.trusted_proxies", vec!["10.0.0.0/8"]).unwrap();
    who();

    let response = TestRequest::new()
        .get("/who")
        .remote_address("10.0.0.5")
        .header("X-Forwarded-For", "198.51.100.1, 203.0.113.7, 10.0.0.9")
        .header("X-Forwarded-Proto", "https")
        .header("X-Forwarded-Host", "example.com")
        .header("X-Forwarded-Port", "8443")
        .await;

    // 10.0.0.9 is a trusted proxy too, so the client is the address before it. The one
    // before the client may have come from the client itself, so it is not believed.
    response.assert_body_deep_equal(json!({
        "ip": "203.0.113.7",
        "protocol": "https",
        "hostname": "example.com",
        "port": 8443,
        "forwarded": "198.51.100.1, 203.0.113.7, 10.0.0.9",
        "host": "example.com",
    }));

    // The same headers from an address out of the list are removed.
    TestRequest::new()
        .get("/who")
        .remote_address("192.0.2.1")
        .header("X-Forwarded-For", "203.0.113.7")
        .await
        .assert_body_contains(json!({ "ip": "192.0.2.1", "forwarded": null }));
}

#[tokio::test]
async fn a_star_trusts_the_proxy_that_connects_and_no_other() {
    Config::set("http.trusted_proxies", vec!["*"]).unwrap();
    who();

    TestRequest::new()
        .get("/who")
        .remote_address("10.0.0.5")
        .header("X-Forwarded-For", "198.51.100.1, 203.0.113.7")
        .await
        .assert_body_contains(json!({ "ip": "203.0.113.7" }));
    TestRequest::new()
        .get("/who")
        .remote_address("10.0.0.5")
        .header("X-Forwarded-For", "203.0.113.7, 10.0.0.5")
        .await
        .assert_body_contains(json!({ "ip": "203.0.113.7" }));
    TestRequest::new()
        .get("/who")
        .remote_address("10.0.0.5")
        .header("X-Forwarded-For", "garbage")
        .await
        .assert_body_contains(json!({ "ip": "10.0.0.5" }));
}

#[tokio::test]
async fn a_trusted_proxy_sends_only_the_headers_of_the_list() {
    Config::set("app.environment", "test").unwrap();
    Config::set("http.trusted_proxies", vec!["10.0.0.0/8"]).unwrap();
    Config::set(
        "http.trusted_forwarded_headers",
        vec!["X-Forwarded-For", "X-Forwarded-Proto"],
    )
    .unwrap();
    who();

    TestRequest::new()
        .get("/who")
        .remote_address("10.0.0.5")
        .header("Host", "api.example.com")
        .header("X-Forwarded-For", "203.0.113.7")
        .header("X-Forwarded-Host", "evil.example")
        .await
        .assert_body_contains(json!({
            "ip": "203.0.113.7",
            "hostname": "api.example.com",
            "host": null,
        }));
}

#[tokio::test]
async fn every_answer_has_the_id_of_its_request() {
    Route::get("/ok", async |ctx: Context| {
        ctx.response.send(json!({ "id": ctx.request.id() }))
    });
    Route::get("/fails", async |_: Context| -> Result<Response> {
        Err(Exception::new("the database is down"))
    });
    Route::get("/own", async |ctx: Context| {
        ctx.response.header("X-Request-Id", "mine").send(())
    });

    let request = TestRequest::new();
    let ok = request.get("/ok").await;
    let id = ok.header("x-request-id").unwrap().to_string();

    assert_eq!(ok.json()["id"], id);
    assert_eq!(id.len(), 36, "a UUID");
    assert!(request.get("/fails").await.header("x-request-id").is_some());
    assert!(
        request
            .get("/missing")
            .await
            .header("x-request-id")
            .is_some()
    );
    assert_eq!(
        request.get("/own").await.header("x-request-id"),
        Some("mine")
    );

    // A client may not choose its id.
    let chosen = request
        .get("/ok")
        .header("X-Request-Id", "chosen-by-the-client")
        .await;

    assert_ne!(chosen.header("x-request-id"), Some("chosen-by-the-client"));
}

#[tokio::test]
async fn the_id_of_a_trusted_proxy_is_kept_when_it_is_safe() {
    Config::set("http.trusted_proxies", vec!["10.0.0.0/8"]).unwrap();
    Route::get("/ok", async |ctx: Context| {
        ctx.response.send(json!({ "id": ctx.request.id() }))
    });

    let request = TestRequest::new();
    let kept = request
        .get("/ok")
        .remote_address("10.0.0.5")
        .header("X-Request-Id", "lb-7f3a")
        .await;

    kept.assert_body_deep_equal(json!({ "id": "lb-7f3a" }));
    assert_eq!(kept.header("x-request-id"), Some("lb-7f3a"));

    let unsafe_id = request
        .get("/ok")
        .remote_address("10.0.0.5")
        .header("X-Request-Id", "a".repeat(200))
        .await;

    assert_eq!(unsafe_id.json()["id"].as_str().unwrap().len(), 36);

    Config::set("http.request_id.use_header", false).unwrap();

    let ignored = request
        .get("/ok")
        .remote_address("10.0.0.5")
        .header("X-Request-Id", "lb-7f3a")
        .await;

    assert_ne!(ignored.json()["id"], "lb-7f3a");
}

#[tokio::test]
async fn the_id_goes_in_another_header_or_in_none() {
    Route::get("/ok", async |ctx: Context| ctx.response.send(()));
    Config::set("http.request_id.header", "X-Correlation-Id").unwrap();

    let request = TestRequest::new();
    let renamed = request.get("/ok").await;

    assert!(renamed.header("x-correlation-id").is_some());
    assert_eq!(renamed.header("x-request-id"), None);

    Config::set("http.request_id.echo", false).unwrap();

    assert_eq!(request.get("/ok").await.header("x-correlation-id"), None);
}

#[tokio::test]
async fn in_production_only_the_host_of_the_application_is_answered() {
    Config::set("app.environment", "production").unwrap();
    Config::set("app.url", "https://example.com").unwrap();
    Route::get("/ok", async |ctx: Context| ctx.response.send(()));

    let request = TestRequest::new();

    for host in ["example.com", "api.example.com", "example.com:8080"] {
        request
            .get("/ok")
            .header("Host", host)
            .await
            .assert_status_code(200);
    }

    for host in ["evil.example", "badexample.com", "localhost"] {
        let response = request.get("/ok").header("Host", host).await;

        response
            .assert_status_code(400)
            .assert_body_contains(json!({ "message": "The host of the request is not trusted." }));
        assert!(response.header("x-request-id").is_some());
    }

    Config::set("app.url", "https://example.net").unwrap();

    for (host, status) in [("example.net", 200), ("example.com", 400)] {
        request
            .get("/ok")
            .header("Host", host)
            .await
            .assert_status_code(status);
    }

    Config::set("http.trusted_hosts", vec!["example.org", "*.example.org"]).unwrap();

    request
        .get("/ok")
        .header("Host", "shop.example.org")
        .await
        .assert_status_code(200);
    request
        .get("/ok")
        .header("Host", "example.com")
        .await
        .assert_status_code(400);

    Config::set("app.environment", "local").unwrap();

    request
        .get("/ok")
        .header("Host", "evil.example")
        .await
        .assert_status_code(200);
}
