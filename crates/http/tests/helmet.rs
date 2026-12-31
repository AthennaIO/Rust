//! The headers of security of each answer, in `http.helmet`, and of a route.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;

const STRICT: &str = "default-src 'self'; base-uri 'self'; font-src 'self' https: data:; form-action 'self'; frame-ancestors 'self'; img-src 'self' data:; object-src 'none'; script-src 'self'; script-src-attr 'none'; style-src 'self' https: 'unsafe-inline'; upgrade-insecure-requests";

#[tokio::test]
async fn every_answer_has_the_headers_of_security_errors_too() {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    Route::get("/fails", async |_: Context| -> Result<Response> {
        Err(Exception::new("the database is down"))
    });

    let request = TestRequest::new();

    for url in ["/orders", "/fails", "/missing"] {
        request
            .get(url)
            .await
            .assert_header_contains(json!({
                "content-security-policy": STRICT,
                "cross-origin-opener-policy": "same-origin",
                "cross-origin-resource-policy": "same-origin",
                "origin-agent-cluster": "?1",
                "referrer-policy": "no-referrer",
                "strict-transport-security": "max-age=31536000; includeSubDomains",
                "x-content-type-options": "nosniff",
                "x-dns-prefetch-control": "off",
                "x-download-options": "noopen",
                "x-frame-options": "SAMEORIGIN",
                "x-permitted-cross-domain-policies": "none",
                "x-xss-protection": "0",
            }))
            .assert_header_not_contains_key("cross-origin-embedder-policy");
    }
}

#[tokio::test]
async fn the_configuration_changes_or_turns_off_each_header() {
    Config::set("http.helmet.x_frame_options", "DENY").unwrap();
    Config::set("http.helmet.strict_transport_security", None::<String>).unwrap();
    Config::set("http.helmet.cross_origin_embedder_policy", "require-corp").unwrap();
    Config::set(
        "http.helmet.content_security_policy",
        Csp::empty()
            .default_src(["'self'", "data:", "*.example.com"])
            .report_only(),
    )
    .unwrap();
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));

    let response = TestRequest::new().get("/orders").await;

    response
        .assert_header_contains(json!({
            "x-frame-options": "DENY",
            "cross-origin-embedder-policy": "require-corp",
            "content-security-policy-report-only": "default-src 'self' data: *.example.com",
        }))
        .assert_header_not_contains_key("strict-transport-security")
        .assert_header_not_contains_key("content-security-policy");

    Config::set("http.helmet.enabled", false).unwrap();

    TestRequest::new()
        .get("/orders")
        .await
        .assert_header_not_contains_key("x-frame-options")
        .assert_header_not_contains_key("x-content-type-options");
}

#[tokio::test]
async fn a_route_changes_some_headers_and_keeps_the_others() {
    Route::get("/widget", async |ctx: Context| {
        ctx.response.html("<p>Hi</p>")
    })
    .helmet(
        Helmet::new()
            .x_frame_options(None)
            .content_security_policy(Csp::new().frame_ancestors(["https://*.example.com"])),
    );
    Route::get("/legacy", async |ctx: Context| ctx.response.send(json!({}))).helmet(Helmet::off());

    let request = TestRequest::new();
    let widget = request.get("/widget").await;

    widget
        .assert_header_not_contains_key("x-frame-options")
        .assert_header_contains(json!({ "x-content-type-options": "nosniff" }));
    assert!(
        widget
            .header("content-security-policy")
            .unwrap()
            .contains("frame-ancestors https://*.example.com;")
    );

    request
        .get("/legacy")
        .await
        .assert_header_not_contains_key("x-frame-options")
        .assert_header_not_contains_key("content-security-policy");
}

#[tokio::test]
async fn the_closest_change_to_the_route_wins() {
    Route::group(|| {
        Route::get("/embed/orders", async |ctx: Context| {
            ctx.response.send(json!([]))
        })
        .helmet(Helmet::new().x_frame_options("DENY"));
        Route::get("/embed/users", async |ctx: Context| {
            ctx.response.send(json!([]))
        });
    })
    .helmet(
        Helmet::new()
            .x_frame_options(None)
            .referrer_policy("same-origin"),
    );

    let request = TestRequest::new();

    request
        .get("/embed/orders")
        .await
        .assert_header_contains(json!({
            "x-frame-options": "DENY",
            "referrer-policy": "same-origin",
        }));
    request
        .get("/embed/users")
        .await
        .assert_header_not_contains_key("x-frame-options")
        .assert_header_contains(json!({ "referrer-policy": "same-origin" }));
}

#[tokio::test]
async fn an_answer_changes_its_own_and_a_header_it_wrote_stays() {
    Route::get("/embed", async |ctx: Context| {
        ctx.response.helmet(Helmet::new().x_frame_options(None));

        ctx.response.html("<p>Hi</p>")
    })
    .helmet(
        Helmet::new()
            .x_frame_options("DENY")
            .referrer_policy("origin"),
    );
    Route::get("/own", async |ctx: Context| {
        ctx.response.header("Referrer-Policy", "strict-origin");

        ctx.response.send(json!({}))
    });

    let request = TestRequest::new();

    request
        .get("/embed")
        .await
        .assert_header_not_contains_key("x-frame-options")
        .assert_header_contains(json!({ "referrer-policy": "origin" }));
    request
        .get("/own")
        .await
        .assert_header_contains(json!({ "referrer-policy": "strict-origin" }));
}

#[tokio::test]
async fn a_nonce_asked_for_is_in_the_policy() {
    Route::get("/home", async |ctx: Context| {
        let nonce = ctx.response.csp_nonce();

        ctx.response.html(format!(
            r#"<script nonce="{}">start()</script><style nonce="{}"></style>"#,
            nonce.script, nonce.style
        ))
    });
    Route::get("/plain", async |ctx: Context| ctx.response.send(json!({})));

    let request = TestRequest::new();
    let home = request.get("/home").await;
    let csp = home.header("content-security-policy").unwrap().to_string();
    let html = home.text();
    let script = html
        .split("nonce=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let style = html
        .split("nonce=\"")
        .nth(2)
        .unwrap()
        .split('"')
        .next()
        .unwrap();

    assert_eq!(script.len(), 32);
    assert_ne!(script, style);
    assert!(
        csp.contains(&format!("script-src 'self' 'nonce-{script}';")),
        "{csp}"
    );
    assert!(
        csp.contains(&format!(
            "style-src 'self' https: 'unsafe-inline' 'nonce-{style}'"
        )),
        "{csp}"
    );
    assert!(
        !request
            .get("/plain")
            .await
            .header("content-security-policy")
            .unwrap()
            .contains("nonce")
    );

    Config::set("http.helmet.enable_csp_nonces", true).unwrap();

    let other = request.get("/plain").await;

    assert!(
        other
            .header("content-security-policy")
            .unwrap()
            .contains("'nonce-")
    );
}
