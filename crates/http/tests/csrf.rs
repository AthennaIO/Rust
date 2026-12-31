//! The protection against requests that other sites forge, the middleware `csrf`.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_validator::prelude::*;

const KEY: &str = "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=";

fn setup() {
    Env::set("APP_KEY", KEY);
    Config::clear();
    Config::set("app.environment", "test").unwrap();
    Route::group(|| {
        Route::get("/token", async |ctx: Context| {
            ctx.response.send(json!({ "token": ctx.session.token()? }))
        });
        Route::post("/email", async |ctx: Context| {
            ctx.response.send(json!({ "changed": true }))
        });
        Route::post("/login", async |ctx: Context| {
            ctx.session.regenerate()?;
            ctx.response.send(json!({ "token": ctx.session.token()? }))
        });
    })
    .middleware("session")
    .middleware("csrf");
}

/// A client that kept the cookies of the session, with its token.
async fn client() -> (TestRequest, String) {
    let request = TestRequest::new();
    let token = request.get("/token").await.json()["token"]
        .as_str()
        .unwrap()
        .to_string();

    (request, token)
}

#[tokio::test]
async fn a_request_of_another_site_without_the_token_is_refused() {
    setup();

    let (request, _) = client().await;
    let response = request
        .post("/email")
        .header("Sec-Fetch-Site", "cross-site")
        .await;

    response
        .assert_status_code(403)
        .assert_header_contains(json!({ "x-csrf-error": "token-mismatch" }))
        .assert_body_contains(json!({ "code": "E_TOKEN_MISMATCH" }));

    // An old browser, that sends no `Sec-Fetch-Site`, needs the token too.
    request
        .post("/email")
        .header("Sec-Fetch-Site", "none")
        .await
        .assert_status_code(403);
    request
        .post("/email")
        .header("Sec-Fetch-Site", "cross-site")
        .header("X-CSRF-TOKEN", "a".repeat(40))
        .await
        .assert_status_code(403);
}

#[tokio::test]
async fn a_request_of_the_application_passes_without_the_token() {
    setup();

    let (request, _) = client().await;

    request
        .post("/email")
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "changed": true }));
}

#[tokio::test]
async fn the_token_comes_in_a_field_or_in_a_header() {
    setup();

    let (request, token) = client().await;
    let cross = |pending: PendingRequest| pending.header("Sec-Fetch-Site", "cross-site");

    cross(request.post("/email").body(json!({ "_token": token })))
        .await
        .assert_status_code(200);
    cross(request.post("/email").field("_token", &token))
        .await
        .assert_status_code(200);
    cross(request.post("/email").header("X-CSRF-TOKEN", &token))
        .await
        .assert_status_code(200);

    // Axios sends the cookie `XSRF-TOKEN` back as it is, encrypted.
    let cookie = request.get("/token").await.headers()["set-cookie"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|each| each.as_str())
        .find(|each| each.starts_with("XSRF-TOKEN="))
        .unwrap()
        .to_string();
    let value = cookie
        .split(';')
        .next()
        .unwrap()
        .trim_start_matches("XSRF-TOKEN=")
        .to_string();

    assert!(!cookie.contains("HttpOnly"), "{cookie}");
    assert!(!value.contains(&token), "{cookie}");
    cross(request.post("/email").header("X-XSRF-TOKEN", value))
        .await
        .assert_status_code(200);
}

#[tokio::test]
async fn the_cookie_of_the_token_follows_a_new_token() {
    setup();

    let (request, old) = client().await;
    let login = request.post("/login").await;
    let new = login.json()["token"].as_str().unwrap().to_string();

    assert_ne!(old, new);
    login.assert_cookie("XSRF-TOKEN", &new);
    request
        .post("/email")
        .header("Sec-Fetch-Site", "cross-site")
        .header("X-CSRF-TOKEN", old)
        .await
        .assert_status_code(403);
}

#[tokio::test]
async fn some_paths_and_the_subdomains_may_be_let_through() {
    setup();
    Route::group(|| {
        Route::post("/webhooks/stripe", async |ctx: Context| {
            ctx.response.send(())
        });
        Route::post("/orders", async |ctx: Context| ctx.response.send(()));
    })
    .middleware("session")
    .middleware(
        PreventRequestForgery::new()
            .except(["webhooks/*"])
            .allow_same_site(),
    );

    let request = TestRequest::new();
    let cross = |url: &str, site: &str| request.post(url).header("Sec-Fetch-Site", site);

    cross("/webhooks/stripe", "cross-site")
        .await
        .assert_status_code(200);
    cross("/orders", "same-site").await.assert_status_code(200);
    cross("/orders", "cross-site").await.assert_status_code(403);
    // Without `allow_same_site()`, a subdomain needs the token.
    request
        .post("/email")
        .header("Sec-Fetch-Site", "same-site")
        .await
        .assert_status_code(403);
}

#[tokio::test]
async fn the_reading_methods_pass_without_the_token() {
    setup();

    TestRequest::new()
        .get("/token")
        .header("Sec-Fetch-Site", "cross-site")
        .await
        .assert_status_code(200)
        .assert_cookie_present("XSRF-TOKEN");
}

#[tokio::test]
async fn the_middleware_needs_a_session_before_it() {
    Env::set("APP_KEY", KEY);
    Config::clear();
    Config::set("app.debug", true).unwrap();
    Route::post("/orders", async |ctx: Context| ctx.response.send(())).middleware("csrf");

    TestRequest::new()
        .post("/orders")
        .await
        .assert_status_code(500)
        .assert_body_contains(json!({ "code": "E_NO_SESSION" }));
}

#[cfg(feature = "view")]
#[tokio::test]
async fn a_view_receives_the_token_of_the_session() {
    setup();
    athenna_view::View::create_template(
        "csrf-form",
        "<form>{{{ csrf_field }}}</form><meta content=\"{{ csrf_token }}\">",
    );
    Route::get("/form", async |ctx: Context| {
        ctx.response.view("csrf-form", json!({})).await
    })
    .middleware("session");

    let request = TestRequest::new();
    let html = request.get("/form").await.text();
    let token = request.get("/token").await.json()["token"]
        .as_str()
        .unwrap()
        .to_string();

    assert_eq!(
        html,
        format!(
            r#"<form><input type="hidden" name="_token" value="{token}"></form><meta content="{token}">"#
        )
    );
}

#[derive(Debug, Validate)]
struct NewEmail {
    email: String,
}

#[derive(RouteSchema)]
struct ChangeEmail {
    body: NewEmail,
}

#[tokio::test]
async fn the_token_of_a_typed_route_is_found_and_not_validated() {
    setup();
    Route::post("/typed/email", async |ctx: Context<ChangeEmail>| {
        ctx.response.send(json!({
            "email": ctx.request.body().email,
            "token": ctx.request.input::<String>("_token")?,
        }))
    })
    .middleware("session")
    .middleware("csrf");

    let (request, token) = client().await;
    let cross = |pending: PendingRequest| pending.header("Sec-Fetch-Site", "cross-site");

    cross(
        request
            .post("/typed/email")
            .body(json!({ "email": "ana@example.com", "_token": token })),
    )
    .await
    .assert_status_code(200)
    .assert_body_deep_equal(json!({ "email": "ana@example.com", "token": null }));
    cross(
        request
            .post("/typed/email")
            .field("email", "ana@example.com")
            .field("_token", &token),
    )
    .await
    .assert_status_code(200);
    cross(
        request
            .post("/typed/email")
            .body(json!({ "email": "ana@example.com" })),
    )
    .await
    .assert_status_code(403);
}
