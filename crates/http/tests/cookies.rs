//! The cookies of a request and of its answer, encrypted with a key of their own.
#![allow(clippy::unwrap_used)]

use std::time::{Duration, SystemTime};

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;

const KEY: &str = "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=";
const OTHER_KEY: &str = "base64:QW5vdGhlcktleUZvclRoZVRlc3RzV2l0aDMyQnl0ZXM=";

fn use_key(key: &str) {
    Env::set("APP_KEY", key);
    Config::clear();
}

/// The `Set-Cookie` headers of an answer.
fn set_cookies(response: &TestResponse) -> Vec<String> {
    response.headers()["set-cookie"]
        .as_array()
        .map(|all| {
            all.iter()
                .filter_map(|each| each.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The value written in a `Set-Cookie`.
fn written(header: &str) -> String {
    header
        .split(';')
        .next()
        .and_then(|pair| pair.split_once('='))
        .map(|(_, value)| value.to_string())
        .unwrap()
}

fn theme_routes() {
    Route::post("/theme", async |ctx: Context| {
        let theme = ctx.request.input::<String>("theme")?.unwrap_or_default();

        ctx.response.cookie(("theme", theme)).send(())
    });
    Route::get("/theme", async |ctx: Context| {
        ctx.response
            .send(json!({ "theme": ctx.request.cookie("theme") }))
    });
}

#[tokio::test]
async fn a_cookie_is_encrypted_and_comes_back_with_the_next_request() {
    use_key(KEY);
    theme_routes();

    let request = TestRequest::new();
    let response = request
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;
    let headers = set_cookies(&response);

    assert_eq!(headers.len(), 1);
    assert!(headers[0].starts_with("theme="), "{headers:?}");
    assert!(!headers[0].contains("dark"), "{headers:?}");
    assert!(
        headers[0].ends_with("; Path=/; HttpOnly; SameSite=Lax"),
        "{headers:?}"
    );
    response
        .assert_cookie("theme", "dark")
        .assert_cookie_present("theme");

    // The client keeps it, as a browser.
    request
        .get("/theme")
        .await
        .assert_body_deep_equal(json!({ "theme": "dark" }));

    // A copy shares the cookies, and forgets them with the client.
    let copy = request.clone();

    copy.get("/theme")
        .await
        .assert_body_deep_equal(json!({ "theme": "dark" }));
    request.clear_cookies();
    copy.get("/theme")
        .await
        .assert_body_deep_equal(json!({ "theme": null }));
}

#[tokio::test]
async fn a_cookie_that_was_changed_or_moved_is_not_read() {
    use_key(KEY);
    theme_routes();
    Route::get("/tour", async |ctx: Context| {
        ctx.response
            .send(json!({ "tour": ctx.request.cookie("tour") }))
    });

    let request = TestRequest::new();
    let value = written(
        &set_cookies(
            &request
                .post("/theme")
                .body(json!({ "theme": "dark" }))
                .await,
        )[0],
    );
    let mut changed = value.clone().into_bytes();

    changed[10] = if changed[10] == b'A' { b'B' } else { b'A' };

    let changed = String::from_utf8(changed).unwrap();

    TestRequest::new()
        .get("/theme")
        .header("Cookie", format!("theme={changed}"))
        .await
        .assert_body_deep_equal(json!({ "theme": null }));
    // The value of `theme` never passes for another cookie.
    TestRequest::new()
        .get("/tour")
        .header("Cookie", format!("tour={value}"))
        .await
        .assert_body_deep_equal(json!({ "tour": null }));
    TestRequest::new()
        .get("/theme")
        .header("Cookie", "theme=dark")
        .await
        .assert_body_deep_equal(json!({ "theme": null }));
}

#[tokio::test]
async fn a_cookie_lasts_only_as_long_as_it_was_given() {
    use_key(KEY);
    Route::post("/promo", async |ctx: Context| {
        ctx.response
            .cookie(Cookie::new("promo", "on").max_age(Duration::from_millis(1500)))
            .send(())
    });
    Route::get("/promo", async |ctx: Context| {
        ctx.response
            .send(json!({ "promo": ctx.request.cookie("promo") }))
    });

    let value = written(&set_cookies(&TestRequest::new().post("/promo").await)[0]);
    let read = || {
        TestRequest::new()
            .get("/promo")
            .header("Cookie", format!("promo={value}"))
    };

    read()
        .await
        .assert_body_deep_equal(json!({ "promo": "on" }));

    tokio::time::sleep(Duration::from_millis(1600)).await;

    // The browser kept it longer, but its value expired with it.
    read()
        .await
        .assert_body_deep_equal(json!({ "promo": null }));
}

#[tokio::test]
async fn a_cookie_has_the_attributes_it_was_given() {
    use_key(KEY);
    Route::post("/attributes", async |ctx: Context| {
        ctx.response
            .cookie(Cookie::new("theme", "dark").max_age(30.days()))
            .cookie(Cookie::new("cookie_consent", "accepted").forever())
            .cookie(
                Cookie::new("tab", "orders")
                    .path("/admin")
                    .domain("example.com")
                    .http_only(false)
                    .same_site(SameSite::Strict),
            )
            .cookie(Cookie::new("embed", "1").same_site(SameSite::None))
            .cookie(Cookie::new("promo", "on").expires(SystemTime::now() + 2.hours()))
            .send(())
    });

    let headers = set_cookies(&TestRequest::new().post("/attributes").await);
    let header = |name: &str| {
        headers
            .iter()
            .find(|header| header.starts_with(&format!("{name}=")))
            .unwrap()
            .clone()
    };

    assert!(header("theme").contains("; Max-Age=2592000; Expires="));
    assert!(header("cookie_consent").contains("; Max-Age=34560000; Expires="));
    assert!(
        header("tab").ends_with("; Path=/admin; Domain=example.com; SameSite=Strict"),
        "{}",
        header("tab")
    );
    // `SameSite=None` is refused by browsers without `Secure`.
    assert!(
        header("embed").ends_with("; Path=/; Secure; HttpOnly; SameSite=None"),
        "{}",
        header("embed")
    );

    let max_age: u64 = header("promo")
        .split("Max-Age=")
        .nth(1)
        .and_then(|rest| rest.split(';').next())
        .unwrap()
        .parse()
        .unwrap();

    assert!((7190..=7200).contains(&max_age), "{max_age}");
}

#[tokio::test]
async fn the_defaults_of_the_cookies_come_from_the_configuration() {
    use_key(KEY);
    theme_routes();
    Config::set("app.environment", "test").unwrap();
    Config::set("app.url", "https://example.com").unwrap();

    let response = TestRequest::new()
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;

    assert!(
        set_cookies(&response)[0].ends_with("; Path=/; Secure; HttpOnly; SameSite=Lax"),
        "{:?}",
        set_cookies(&response)
    );

    Config::set("http.cookies.secure", false).unwrap();
    Config::set("http.cookies.domain", "example.com").unwrap();
    Config::set("http.cookies.same_site", SameSite::Strict).unwrap();
    Config::set("http.cookies.http_only", false).unwrap();

    let response = TestRequest::new()
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;

    assert!(
        set_cookies(&response)[0].ends_with("; Path=/; Domain=example.com; SameSite=Strict"),
        "{:?}",
        set_cookies(&response)
    );
}

#[tokio::test]
async fn a_plain_cookie_is_read_and_written_as_it_is() {
    use_key(KEY);
    theme_routes();
    Config::set("http.cookies.plain", ["theme"]).unwrap();

    let request = TestRequest::new();
    let response = request
        .post("/theme")
        .body(json!({ "theme": "dark mode; really" }))
        .await;

    assert!(
        set_cookies(&response)[0].starts_with("theme=dark%20mode%3B%20really;"),
        "{:?}",
        set_cookies(&response)
    );
    response.assert_cookie("theme", "dark mode; really");
    request
        .get("/theme")
        .await
        .assert_body_deep_equal(json!({ "theme": "dark mode; really" }));
    // A script of the page wrote it.
    TestRequest::new()
        .get("/theme")
        .header("Cookie", "theme=light")
        .await
        .assert_body_deep_equal(json!({ "theme": "light" }));
}

#[tokio::test]
async fn a_cookie_takes_the_place_of_one_with_the_same_name_path_and_domain() {
    use_key(KEY);
    Route::post("/twice", async |ctx: Context| {
        ctx.response
            .cookie(("theme", "light"))
            .cookie(Cookie::new("theme", "admin").path("/admin"))
            .cookie(("theme", "dark"))
            .header("Set-Cookie", "other=1; Path=/")
            .send(())
    });

    let response = TestRequest::new().post("/twice").await;
    let headers = set_cookies(&response);

    assert_eq!(headers.len(), 3, "{headers:?}");
    assert!(headers.iter().any(|header| header.contains("Path=/admin")));
    response.assert_cookie("theme", "dark");
}

#[tokio::test]
async fn a_cookie_is_deleted_with_its_path() {
    use_key(KEY);
    theme_routes();
    Route::post("/tab", async |ctx: Context| {
        ctx.response
            .cookie(Cookie::new("tab", "orders").path("/admin"))
            .send(())
    });
    Route::get("/admin/tab", async |ctx: Context| {
        ctx.response
            .send(json!({ "tab": ctx.request.cookie("tab") }))
    });
    Route::get("/administrator/tab", async |ctx: Context| {
        ctx.response
            .send(json!({ "tab": ctx.request.cookie("tab") }))
    });
    Route::delete("/admin/tab", async |ctx: Context| {
        ctx.response
            .without_cookie(Cookie::new("tab", "").path("/admin"))
            .without_cookie("theme")
            .send(())
    });

    let request = TestRequest::new();

    request
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;
    request.post("/tab").await;
    request
        .get("/admin/tab")
        .await
        .assert_body_deep_equal(json!({ "tab": "orders" }));
    // A cookie of `/admin` never goes to `/administrator`.
    request
        .get("/administrator/tab")
        .await
        .assert_body_deep_equal(json!({ "tab": null }));

    let response = request.delete("/admin/tab").await;
    let headers = set_cookies(&response);

    response
        .assert_cookie_expired("tab")
        .assert_cookie_expired("theme");
    assert!(
        headers.iter().all(|header| {
            header.contains("=; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT")
        }),
        "{headers:?}"
    );
    assert_eq!(response.cookie("tab"), None);
    request
        .get("/admin/tab")
        .await
        .assert_body_deep_equal(json!({ "tab": null }));
    request
        .get("/theme")
        .await
        .assert_body_deep_equal(json!({ "theme": null }));
}

#[tokio::test]
async fn a_cookie_of_a_previous_key_is_still_read() {
    use_key(KEY);
    theme_routes();

    let value = written(
        &set_cookies(
            &TestRequest::new()
                .post("/theme")
                .body(json!({ "theme": "dark" }))
                .await,
        )[0],
    );

    Env::set("APP_PREVIOUS_KEYS", KEY);
    use_key(OTHER_KEY);

    TestRequest::new()
        .get("/theme")
        .header("Cookie", format!("theme={value}"))
        .await
        .assert_body_deep_equal(json!({ "theme": "dark" }));
}

#[tokio::test]
async fn the_cookies_sent_by_the_test_are_encrypted_as_the_application_does() {
    use_key(KEY);
    theme_routes();
    Route::get("/cookies", async |ctx: Context| {
        ctx.response.send(ctx.request.cookies())
    });

    let request = TestRequest::new();

    request
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;
    // `.cookie()` goes over the one of the client.
    request
        .get("/theme")
        .cookie("theme", "light")
        .await
        .assert_body_deep_equal(json!({ "theme": "light" }));
    request
        .get("/cookies")
        .cookie("tour", "done")
        .header("Cookie", "foreign=1")
        .await
        .assert_body_deep_equal(json!({ "theme": "dark", "tour": "done" }));
}

#[tokio::test]
async fn a_cookie_too_big_or_with_a_wrong_name_fails_in_the_tests() {
    use_key(KEY);
    Config::set("app.environment", "test").unwrap();
    Route::post("/big", async |ctx: Context| {
        ctx.response.cookie(("notes", "a".repeat(4000))).send(())
    });
    Route::post("/name", async |ctx: Context| {
        ctx.response.cookie(("a b", "1")).send(())
    });

    TestRequest::new()
        .post("/big")
        .await
        .assert_status_code(500);
    TestRequest::new()
        .post("/name")
        .await
        .assert_status_code(500);
}

#[tokio::test]
async fn a_cookie_too_big_is_left_out_in_production() {
    use_key(KEY);
    Config::set("app.environment", "production").unwrap();
    Config::set("app.debug", false).unwrap();
    Route::post("/big", async |ctx: Context| {
        ctx.response
            .cookie(("notes", "a".repeat(4000)))
            .cookie(("theme", "dark"))
            .send(())
    });

    TestRequest::new()
        .post("/big")
        .await
        .assert_status_code(200)
        .assert_cookie_missing("notes")
        .assert_cookie("theme", "dark");
}

#[tokio::test]
async fn an_application_without_a_key_only_fails_when_it_writes_a_cookie() {
    Env::set("APP_KEY", "");
    Config::clear();
    Config::set("app.environment", "test").unwrap();
    theme_routes();

    TestRequest::new()
        .get("/theme")
        .header("Cookie", "theme=dark")
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "theme": null }));
    TestRequest::new()
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await
        .assert_status_code(500);
}
