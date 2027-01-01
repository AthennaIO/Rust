//! The URLs of the named routes, signed or not, and the middleware `signed_url`.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;

const KEY: &str = "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=";
const OTHER_KEY: &str = "another-application-key-with-32-chars!!";
const INFO: &str = "athenna:http:v1:signed-url";

fn setup() {
    Env::set("APP_KEY", KEY);
    Config::clear();
    Config::set("app.environment", "test").unwrap();
    Route::get("/users/:id", async |ctx: Context| {
        ctx.response.send(json!({
            "id": ctx.request.param::<String>("id")?,
            "tab": ctx.request.query::<String>("tab")?,
            "tags": ctx.request.queries()["tags"].clone(),
            "status": ctx.request.query::<String>("filter.status")?,
            "q": ctx.request.query::<String>("q")?,
            "signed": ctx.request.has_valid_signature(),
        }))
    })
    .name("users.show");
    Route::get("/unsubscribe/:user", async |ctx: Context| {
        ctx.response
            .send(json!({ "user": ctx.request.param::<u64>("user")? }))
    })
    .name("unsubscribe")
    .middleware("signed_url");
    Route::get("/links", async |ctx: Context| {
        let params: String = ctx.request.query("params")?.unwrap_or_default();
        let params: Value = serde_json::from_str(&params).unwrap_or(json!({}));
        let name: String = ctx.request.query("name")?.unwrap_or_default();
        let url = match ctx.request.query::<u64>("expires_in")? {
            Some(seconds) => {
                Route::temporary_signed_url(&name, Duration::from_secs(seconds), params)?
            }
            None => Route::signed_url(&name, params)?,
        };

        ctx.response.send(json!({ "url": url }))
    });
}

/// A signed URL made in a request of the application, without its protocol and host.
async fn link(name: &str, params: Value, expires_in: Option<u64>) -> String {
    let mut request = TestRequest::new()
        .get("/links")
        .query("name", name)
        .query("params", params.to_string());

    if let Some(seconds) = expires_in {
        request = request.query("expires_in", seconds);
    }

    let url = request.await.json()["url"].as_str().unwrap().to_string();

    url.strip_prefix("http://localhost").unwrap().to_string()
}

#[tokio::test]
async fn a_url_of_a_route_is_made_by_its_name() {
    setup();
    Config::set("app.url", "https://example.com/").unwrap();

    // Outside a request, the URL of the application.
    assert_eq!(
        Route::url("users.show", json!({ "id": 7, "tab": "posts" })).unwrap(),
        "https://example.com/users/7?tab=posts"
    );

    // In a request, its protocol and host.
    Route::get("/here", async |ctx: Context| {
        ctx.response
            .send(json!({ "url": Route::url("users.show", json!({ "id": 7 }))? }))
    });
    TestRequest::new()
        .get("/here")
        .header("Host", "shop.example.com")
        .await
        .assert_body_deep_equal(json!({ "url": "http://shop.example.com/users/7" }));
}

#[tokio::test]
async fn the_parameters_of_a_url_are_encoded_and_read_back() {
    setup();
    Config::set("app.url", "http://localhost").unwrap();

    let url = Route::url(
        "users.show",
        json!({
            "id": "a b/c?",
            "tags": ["a", "b"],
            "filter": { "status": "paid" },
            "q": "rock & roll+",
            "nothing": null,
        }),
    )
    .unwrap();

    assert_eq!(
        url,
        "http://localhost/users/a%20b%2Fc%3F?tags%5B%5D=a&tags%5B%5D=b&filter%5Bstatus%5D=paid&q=rock%20%26%20roll%2B"
    );
    TestRequest::new()
        .get(url.strip_prefix("http://localhost").unwrap())
        .await
        .assert_body_contains(json!({
            "id": "a b/c?",
            "tags": ["a", "b"],
            "status": "paid",
            "q": "rock & roll+",
        }));
}

#[tokio::test]
async fn a_url_of_a_route_that_does_not_exist_or_lacks_a_parameter_fails() {
    setup();

    let missing = Route::url("users.missing", ()).unwrap_err();
    let lacking = Route::url("users.show", json!({ "tab": "posts" })).unwrap_err();
    let list = Route::url("users.show", json!([7])).unwrap_err();
    let reserved = Route::signed_url("users.show", json!({ "id": 7, "expires": 1 })).unwrap_err();

    assert_eq!(missing.code, "E_ROUTE_NOT_FOUND");
    assert_eq!(lacking.code, "E_MISSING_PARAMETER");
    assert_eq!(list.code, "E_INVALID_PARAMETERS");
    assert_eq!(reserved.code, "E_RESERVED_PARAMETER");
}

#[tokio::test]
async fn a_signed_url_opens_only_as_it_was_made() {
    setup();

    let url = link(
        "unsubscribe",
        json!({ "user": 7, "list": "news letter" }),
        None,
    )
    .await;

    assert!(
        url.starts_with("/unsubscribe/7?list=news%20letter&signature="),
        "{url}"
    );
    TestRequest::new()
        .get(&url)
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "user": 7 }));

    let refused = |url: String| async move {
        TestRequest::new()
            .get(&url)
            .await
            .assert_status_code(403)
            .assert_body_contains(json!({ "code": "E_INVALID_SIGNATURE" }));
    };

    refused(url.replace("/7?", "/8?")).await;
    refused(url.replace("news%20letter", "news+letter")).await;
    refused(url.replace("list=", "lists=")).await;
    refused(format!("{url}&utm_source=mail")).await;
    refused(url.split("&signature=").next().unwrap().to_string()).await;
    refused(format!("{url}&signature=0")).await;

    // The host is not signed, so a proxy with `https` does not break it.
    TestRequest::new()
        .get(&url)
        .header("Host", "other.example.com")
        .header("X-Forwarded-Proto", "https")
        .await
        .assert_status_code(200);
}

#[tokio::test]
async fn a_signed_url_may_leave_out_names_that_mail_clients_add() {
    setup();
    Route::get("/invoices/:id", async |ctx: Context| ctx.response.send(()))
        .name("invoices.download")
        .middleware(ValidateSignature::ignore(["utm_source", "utm_campaign"]));

    let url = link("invoices.download", json!({ "id": 42 }), None).await;

    TestRequest::new()
        .get(&format!("{url}&utm_source=mail&utm_campaign%5B%5D=a"))
        .await
        .assert_status_code(200);
    TestRequest::new()
        .get(&format!("{url}&fbclid=1"))
        .await
        .assert_status_code(403);

    // The names of the configuration, of every check.
    Config::set("http.signed_urls.ignore", ["fbclid"]).unwrap();
    TestRequest::new()
        .get(&format!("{url}&fbclid=1"))
        .await
        .assert_status_code(200);

    // `has_valid_signature()` leaves them out too, wherever they are.
    let shown = link("users.show", json!({ "id": 7 }), None).await;

    TestRequest::new()
        .get(&shown.replacen('?', "?fbclid=1&", 1))
        .await
        .assert_body_contains(json!({ "signed": true }));
}

#[tokio::test]
async fn a_temporary_signed_url_expires() {
    setup();

    let url = link("unsubscribe", json!({ "user": 7 }), Some(60)).await;

    assert!(url.contains("?expires="), "{url}");
    TestRequest::new().get(&url).await.assert_status_code(200);

    // A later time is another URL.
    let expires = url
        .split("expires=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    let later: u64 = expires.parse::<u64>().unwrap() + 3600;

    TestRequest::new()
        .get(&url.replace(expires, &later.to_string()))
        .await
        .assert_body_contains(json!({ "code": "E_INVALID_SIGNATURE" }));

    // One signed for a time that passed.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let past = format!("/unsubscribe/7?expires={}", now - 1);
    let signature = athenna_crypt::framework::sign(INFO, past.as_bytes()).unwrap();

    TestRequest::new()
        .get(&format!("{past}&signature={signature}"))
        .await
        .assert_status_code(403)
        .assert_body_contains(json!({ "code": "E_EXPIRED_SIGNATURE" }));

    // A time too long for the clock fails, and does not panic.
    let error = Route::temporary_signed_url("unsubscribe", Duration::MAX, json!({ "user": 7 }))
        .unwrap_err();

    assert_eq!(error.code, "E_INVALID_PARAMETERS");
}

#[tokio::test]
async fn a_signed_url_of_a_previous_key_still_opens() {
    setup();

    let url = link("unsubscribe", json!({ "user": 7 }), None).await;

    Env::set("APP_KEY", OTHER_KEY);
    Env::set("APP_PREVIOUS_KEYS", KEY);
    Config::clear();
    Config::set("app.environment", "test").unwrap();
    TestRequest::new().get(&url).await.assert_status_code(200);

    // Without the previous key, it is of nobody.
    Env::set("APP_PREVIOUS_KEYS", "");
    Config::clear();
    Config::set("app.environment", "test").unwrap();
    TestRequest::new().get(&url).await.assert_status_code(403);
}

#[tokio::test]
async fn a_method_checks_the_signature_without_the_middleware() {
    setup();

    let url = link("users.show", json!({ "id": 7 }), None).await;

    TestRequest::new()
        .get(&url)
        .await
        .assert_body_contains(json!({ "signed": true }));
    TestRequest::new()
        .get("/users/7")
        .await
        .assert_body_contains(json!({ "signed": false }));
}

#[tokio::test]
async fn the_lists_of_a_signed_url_keep_their_order_and_encoding() {
    setup();

    let url = link("users.show", json!({ "id": 7, "tags": ["a", "b"] }), None).await;

    assert!(
        url.starts_with("/users/7?tags%5B%5D=a&tags%5B%5D=b&signature="),
        "{url}"
    );
    TestRequest::new()
        .get(&url)
        .await
        .assert_body_contains(json!({ "tags": ["a", "b"], "signed": true }));
    TestRequest::new()
        .get(&url.replace("tags%5B%5D=a&tags%5B%5D=b", "tags%5B%5D=b&tags%5B%5D=a"))
        .await
        .assert_body_contains(json!({ "signed": false }));
    TestRequest::new()
        .get(&url.replace("%5B%5D", "[]"))
        .await
        .assert_body_contains(json!({ "tags": ["a", "b"], "signed": false }));
}

#[tokio::test]
async fn the_names_to_ignore_come_from_the_environment() {
    Env::set("APP_SIGNED_URL_IGNORE", "utm_source, fbclid");
    setup();

    let url = link("unsubscribe", json!({ "user": 7 }), None).await;

    TestRequest::new()
        .get(&format!("{url}&utm_source=mail&fbclid=1"))
        .await
        .assert_status_code(200);

    Env::set("APP_SIGNED_URL_IGNORE", "");
}

#[tokio::test]
async fn a_signed_url_without_a_key_fails_as_the_application_does() {
    setup();

    let url = link("users.show", json!({ "id": 7 }), None).await;

    Env::set("APP_KEY", "");
    Config::clear();
    Config::set("app.environment", "test").unwrap();

    // The middleware tells the key is missing, and the method only that it is not valid.
    TestRequest::new()
        .get(&url.replacen("/users/7", "/unsubscribe/7", 1))
        .await
        .assert_status_code(500);
    TestRequest::new()
        .get(&url)
        .await
        .assert_body_contains(json!({ "signed": false }));
    assert!(Route::signed_url("unsubscribe", json!({ "user": 7 })).is_err());
}

#[tokio::test]
async fn the_rest_of_a_path_and_a_name_given_twice_make_their_urls() {
    setup();
    Config::set("app.url", "http://localhost").unwrap();
    Route::get("/docs/*", async |ctx: Context| {
        ctx.response
            .send(json!({ "page": ctx.request.param::<String>("*")? }))
    })
    .name("docs");
    Route::get("/orders", async |ctx: Context| ctx.response.send(())).name("orders");
    Route::get("/v2/orders", async |ctx: Context| ctx.response.send(())).name("orders");

    let url = Route::url("docs", json!({ "*": "guide/getting started.md" })).unwrap();

    assert_eq!(url, "http://localhost/docs/guide/getting%20started.md");
    TestRequest::new()
        .get(url.strip_prefix("http://localhost").unwrap())
        .await
        .assert_body_deep_equal(json!({ "page": "guide/getting started.md" }));

    // The last one, as Laravel.
    assert_eq!(
        Route::url("orders", ()).unwrap(),
        "http://localhost/v2/orders"
    );
}

static FINISHED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[tokio::test]
async fn the_interceptors_and_the_terminators_make_urls_of_their_request() {
    setup();
    Route::get("/orders/:id", async |ctx: Context| {
        ctx.response.send(json!({}))
    })
    .name("orders.show")
    .interceptor(async |_: Context| {
        Ok(json!({ "url": Route::url("orders.show", json!({ "id": 7 }))? }))
    })
    .terminator(async |_: Context| {
        *FINISHED.lock().unwrap() = Some(Route::url("orders.show", json!({ "id": 8 }))?);

        Ok(())
    });

    TestRequest::new()
        .get("/orders/7")
        .header("Host", "shop.example.com")
        .await
        .assert_body_deep_equal(json!({ "url": "http://shop.example.com/orders/7" }));

    assert_eq!(
        FINISHED.lock().unwrap().as_deref(),
        Some("http://shop.example.com/orders/8")
    );
}

#[cfg(feature = "cache")]
#[tokio::test]
async fn a_url_that_works_once_refuses_the_second_request() {
    setup();

    let make = || {
        Route::single_use_signed_url("unsubscribe", Duration::from_secs(60), json!({ "user": 7 }))
            .unwrap()
    };
    let (one, two) = (make(), make());
    let open = async |url: &str| {
        let path = &url[url.find("/unsubscribe").unwrap()..];

        TestRequest::new().get(path).await
    };

    assert_ne!(one, two, "each URL is its own, also in the same second");
    open(&one).await.assert_status_code(200);
    open(&one)
        .await
        .assert_status_code(403)
        .assert_body_contains(json!({ "code": "E_USED_SIGNATURE" }));
    open(&two).await.assert_status_code(200);

    // Written in another way, or without its mark, it is not a new URL.
    let three = make();

    open(&three).await.assert_status_code(200);

    let first = three.split("once=").nth(1).unwrap().chars().next().unwrap();
    let encoded = three.replacen(
        &format!("once={first}"),
        &format!("once=%{:02X}", u32::from(first)),
        1,
    );
    let (before, after) = three.split_once("once=").unwrap();
    let without = format!("{before}{}", after.split_once('&').unwrap().1);

    for url in [encoded, without] {
        open(&url).await.assert_status_code(403);
    }
}

#[cfg(feature = "cache")]
#[tokio::test]
async fn of_many_requests_at_the_same_time_only_one_uses_the_url() {
    setup();

    let url =
        Route::single_use_signed_url("unsubscribe", Duration::from_secs(60), json!({ "user": 7 }))
            .unwrap();
    let path = url[url.find("/unsubscribe").unwrap()..].to_string();
    let requests = (0..20).map(|_| {
        let path = path.clone();

        tokio::spawn(async move { TestRequest::new().get(&path).await.status() })
    });
    let mut passed = 0;

    for request in requests.collect::<Vec<_>>() {
        passed += usize::from(request.await.unwrap() == 200);
    }

    assert_eq!(passed, 1);
}

#[cfg(feature = "cache")]
#[tokio::test]
async fn a_url_that_works_once_is_refused_without_the_cache() {
    setup();

    let url =
        Route::single_use_signed_url("unsubscribe", Duration::from_secs(60), json!({ "user": 7 }))
            .unwrap();
    let path = &url[url.find("/unsubscribe").unwrap()..];

    Config::set("cache.stores.memory.enabled", false).unwrap();

    TestRequest::new().get(path).await.assert_status_code(500);
}
