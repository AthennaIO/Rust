//! How many requests each client may make, in `http.rate_limit`, and the limits of routes.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;

fn orders() {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    Route::get("/users", async |ctx: Context| ctx.response.send(json!([])));
}

#[tokio::test]
async fn every_route_has_the_limit_of_the_configuration() {
    orders();

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({
            "x-ratelimit-limit": "1000",
            "x-ratelimit-remaining": "999",
            "x-ratelimit-reset": "60",
        }));
}

#[tokio::test]
async fn past_the_limit_the_answer_is_a_429_until_the_window_ends() {
    Config::set("http.rate_limit.max", 2).unwrap();
    orders();

    let request = TestRequest::new();

    request.get("/orders").await.assert_status_code(200);
    // The routes and the URLs without a route share the counter of the client.
    request.get("/missing").await.assert_status_code(404);

    let response = request.get("/users").await;

    response
        .assert_status_code(429)
        .assert_header_contains(json!({
            "x-ratelimit-limit": "2",
            "x-ratelimit-remaining": "0",
            "x-ratelimit-reset": "60",
            "retry-after": "60",
        }))
        .assert_body_contains(json!({
            "code": "E_TOO_MANY_REQUESTS_ERROR",
            "message": "Rate limit exceeded, retry in 1 minute",
        }));

    // Another client has its own counter.
    request
        .get("/orders")
        .remote_address("203.0.113.7")
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({ "x-ratelimit-remaining": "1" }));
}

#[tokio::test]
async fn a_client_past_the_limit_is_answered_before_its_body_is_read() {
    Config::set("http.rate_limit.max", 1).unwrap();
    Config::set("http.body_limit", 10).unwrap();
    Route::post("/orders", async |ctx: Context| ctx.response.send(json!({})));

    let request = TestRequest::new();
    let big = json!({ "note": "a body bigger than the limit" });

    request
        .post("/orders")
        .body(big.clone())
        .await
        .assert_status_code(413);
    request
        .post("/orders")
        .body(big)
        .await
        .assert_status_code(429);
}

#[tokio::test]
async fn the_limit_of_a_route_counts_before_its_body_unless_a_closure_needs_it() {
    Config::set("http.body_limit", 10).unwrap();
    Route::post("/avatars", async |ctx: Context| {
        ctx.response.send(json!({}))
    })
    .rate_limit(RateLimit::per_minute(1).bucket("avatars"));
    // `.by()` reads what a middleware found, so it counts after the middlewares.
    Route::post("/notes", async |ctx: Context| ctx.response.send(json!({})))
        .middleware(async |ctx: Context| {
            ctx.data.set("user", "ana".to_string());
            Ok(())
        })
        .rate_limit(RateLimit::per_minute(1).by(async |ctx: Context| {
            ctx.data
                .get::<String>("user")
                .map(|user| user.to_string())
                .unwrap_or_default()
        }));

    let request = TestRequest::new();
    let big = json!({ "note": "a body bigger than the limit" });

    for (path, second) in [("/avatars", 429), ("/notes", 413)] {
        request
            .post(path)
            .body(big.clone())
            .await
            .assert_status_code(413);
        request
            .post(path)
            .body(big.clone())
            .await
            .assert_status_code(second);
    }

    request
        .post("/notes")
        .body(json!({}))
        .await
        .assert_status_code(200);
    request
        .post("/notes")
        .body(json!({}))
        .await
        .assert_status_code(429);
}

#[tokio::test]
async fn a_limit_given_as_a_middleware_counts_too() {
    Route::get("/reports", async |ctx: Context| {
        ctx.response.send(json!([]))
    })
    .middleware(RateLimit::per_minute(1).bucket("reports"));

    let request = TestRequest::new();

    request.get("/reports").await.assert_status_code(200);
    request.get("/reports").await.assert_status_code(429);
}

#[tokio::test]
async fn the_429_of_a_route_has_its_headers() {
    Route::get("/reports", async |ctx: Context| {
        ctx.response.send(json!([]))
    })
    .helmet(Helmet::off())
    .rate_limit(RateLimit::per_minute(1).bucket("reports"));

    let request = TestRequest::new();

    request.get("/reports").await.assert_status_code(200);
    request
        .get("/reports")
        .await
        .assert_status_code(429)
        .assert_header_not_contains_key("x-frame-options");
}

#[tokio::test]
async fn a_route_with_a_limit_of_its_own_leaves_the_one_of_the_configuration() {
    Config::set("http.rate_limit.max", 1).unwrap();
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])))
        .rate_limit(RateLimit::per_minute(3));
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"))
        .rate_limit(RateLimit::none());

    let request = TestRequest::new();

    for left in ["2", "1", "0"] {
        request
            .get("/orders")
            .await
            .assert_status_code(200)
            .assert_header_contains(
                json!({ "x-ratelimit-limit": "3", "x-ratelimit-remaining": left }),
            );
    }

    request.get("/orders").await.assert_status_code(429);

    for _ in 0..3 {
        request
            .get("/health")
            .await
            .assert_status_code(200)
            .assert_header_not_contains_key("x-ratelimit-limit");
    }
}

#[tokio::test]
async fn the_routes_with_the_same_limit_share_a_counter_and_a_bucket_has_its_own() {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])))
        .rate_limit(RateLimit::per_minute(2));
    Route::get("/users", async |ctx: Context| ctx.response.send(json!([])))
        .rate_limit(RateLimit::per_minute(2));
    Route::post("/uploads", async |ctx: Context| {
        ctx.response.send(json!({}))
    })
    .rate_limit(RateLimit::per_minute(2).bucket("uploads"));

    let request = TestRequest::new();

    request.get("/orders").await.assert_status_code(200);
    request.get("/users").await.assert_status_code(200);
    request.get("/orders").await.assert_status_code(429);
    request.post("/uploads").await.assert_status_code(200);
    request.post("/uploads").await.assert_status_code(200);
    request.post("/uploads").await.assert_status_code(429);
}

#[tokio::test]
async fn every_window_of_a_limit_must_have_room() {
    Route::get("/exports", async |ctx: Context| {
        ctx.response.send(json!([]))
    })
    .rate_limit(
        RateLimit::per_minute(3)
            .and(RateLimit::per_day(2))
            .bucket("exports"),
    );

    let request = TestRequest::new();

    // The answer shows the window with the fewest requests left.
    request
        .get("/exports")
        .await
        .assert_header_contains(json!({ "x-ratelimit-limit": "2", "x-ratelimit-remaining": "1" }));
    request.get("/exports").await.assert_status_code(200);
    request
        .get("/exports")
        .await
        .assert_status_code(429)
        .assert_header_contains(json!({ "retry-after": "86400" }));
}

#[tokio::test]
async fn the_limits_of_groups_and_routes_all_count() {
    Route::group(|| {
        Route::get("/api/orders", async |ctx: Context| {
            ctx.response.send(json!([]))
        })
        .rate_limit(RateLimit::per_minute(1).bucket("orders"));
        Route::get("/api/users", async |ctx: Context| {
            ctx.response.send(json!([]))
        });
        Route::get("/api/health", async |ctx: Context| ctx.response.send("ok"))
            .rate_limit(RateLimit::none());
        Route::group(|| {
            Route::get("/api/open", async |ctx: Context| ctx.response.send("ok"));
        })
        .rate_limit(RateLimit::none());
    })
    .rate_limit(RateLimit::per_minute(5).bucket("api"));
    Config::set("http.rate_limit.max", 1).unwrap();

    let request = TestRequest::new();

    request.get("/api/orders").await.assert_status_code(200);
    request.get("/api/orders").await.assert_status_code(429);

    // `/api/users` has only the limit of the group, whose counter has the two of before.
    request
        .get("/api/users")
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({ "x-ratelimit-limit": "5", "x-ratelimit-remaining": "2" }));

    for url in ["/api/health", "/api/open", "/api/health", "/api/open"] {
        request
            .get(url)
            .await
            .assert_status_code(200)
            .assert_header_not_contains_key("x-ratelimit-limit");
    }
}

#[tokio::test]
async fn a_client_that_insists_is_banned_with_a_403() {
    static BANNED: AtomicU64 = AtomicU64::new(0);

    Route::get("/login", async |ctx: Context| ctx.response.send(json!({}))).rate_limit(
        RateLimit::per_minute(1)
            .ban(1)
            .on_ban_reach(async |_: Context, _: String| {
                BANNED.fetch_add(1, Ordering::SeqCst);
            }),
    );

    let request = TestRequest::new();

    request.get("/login").await.assert_status_code(200);
    request.get("/login").await.assert_status_code(429);
    request
        .get("/login")
        .await
        .assert_status_code(403)
        .assert_header_contains(json!({ "retry-after": "60" }))
        .assert_body_contains(json!({ "message": "Rate limit exceeded, retry in 1 minute" }));
    assert_eq!(BANNED.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn continue_exceeding_starts_the_window_again_with_each_try() {
    Route::get("/plain", async |ctx: Context| ctx.response.send("ok"))
        .rate_limit(RateLimit::per(1, 1.seconds()));
    Route::get("/strict", async |ctx: Context| ctx.response.send("ok")).rate_limit(
        RateLimit::per(1, 1.seconds())
            .bucket("strict")
            .continue_exceeding(),
    );

    let request = TestRequest::new();

    for url in ["/plain", "/strict"] {
        request.get(url).await.assert_status_code(200);
    }

    tokio::time::sleep(Duration::from_millis(600)).await;

    for url in ["/plain", "/strict"] {
        request.get(url).await.assert_status_code(429);
    }

    tokio::time::sleep(Duration::from_millis(600)).await;

    request.get("/plain").await.assert_status_code(200);
    request.get("/strict").await.assert_status_code(429);
}

#[tokio::test]
async fn exponential_backoff_doubles_the_wait_with_each_try() {
    Route::get("/login", async |ctx: Context| ctx.response.send("ok"))
        .rate_limit(RateLimit::per(1, 1.seconds()).exponential_backoff());

    let request = TestRequest::new();

    request.get("/login").await.assert_status_code(200);

    for wait in ["1", "2", "4", "8"] {
        request
            .get("/login")
            .await
            .assert_status_code(429)
            .assert_header_contains(json!({ "retry-after": wait }));
    }
}

#[tokio::test]
async fn by_counts_who_the_closure_says_and_global_counts_everybody_together() {
    Route::get("/reports", async |ctx: Context| ctx.response.send("ok")).rate_limit(
        RateLimit::per_minute(1)
            .bucket("reports")
            .by(async |ctx: Context| ctx.request.header("x-team").unwrap_or_default().to_string()),
    );
    Route::post("/signups", async |ctx: Context| ctx.response.send("ok"))
        .rate_limit(RateLimit::per_minute(2).bucket("signups").global());

    let request = TestRequest::new();
    let team = |name: &'static str, address: &'static str| {
        request
            .get("/reports")
            .header("x-team", name)
            .remote_address(address)
    };

    team("lima", "203.0.113.1").await.assert_status_code(200);
    team("lima", "203.0.113.2").await.assert_status_code(429);
    team("ana", "203.0.113.1").await.assert_status_code(200);

    request
        .post("/signups")
        .remote_address("203.0.113.1")
        .await
        .assert_status_code(200);
    request
        .post("/signups")
        .remote_address("203.0.113.2")
        .await
        .assert_status_code(200);
    request
        .post("/signups")
        .remote_address("198.51.100.9")
        .await
        .assert_status_code(429);
}

#[tokio::test]
async fn an_ipv6_network_is_one_client_and_an_ipv4_in_ipv6_is_itself() {
    Config::set("http.rate_limit.max", 1).unwrap();
    orders();

    let request = TestRequest::new();
    let from = |address: &'static str| request.get("/orders").remote_address(address);

    from("2001:db8:1:2::1").await.assert_status_code(200);
    from("2001:db8:1:2:ffff::9").await.assert_status_code(429);
    from("2001:db8:1:3::1").await.assert_status_code(200);
    from("::ffff:203.0.113.7").await.assert_status_code(200);
    from("::ffff:203.0.113.8").await.assert_status_code(200);
    from("203.0.113.7").await.assert_status_code(429);
}

#[tokio::test]
async fn the_allowed_clients_have_no_limit() {
    Config::set("http.rate_limit.max", 1).unwrap();
    Config::set(
        "http.rate_limit.allow_list",
        vec!["10.0.0.0/8", "203.0.113.7"],
    )
    .unwrap();
    orders();
    Route::get("/status", async |ctx: Context| ctx.response.send("ok")).rate_limit(
        RateLimit::per_minute(1)
            .bucket("status")
            .allow(async |ctx: Context| ctx.request.header("user-agent") == Some("Monitor/1.0")),
    );

    let request = TestRequest::new();

    for address in ["10.1.2.3", "10.1.2.3", "203.0.113.7", "203.0.113.7"] {
        request
            .get("/orders")
            .remote_address(address)
            .await
            .assert_status_code(200)
            .assert_header_not_contains_key("x-ratelimit-limit");
    }

    for _ in 0..2 {
        request
            .get("/status")
            .header("user-agent", "Monitor/1.0")
            .remote_address("198.51.100.1")
            .await
            .assert_status_code(200);
    }

    request
        .get("/status")
        .remote_address("198.51.100.1")
        .await
        .assert_status_code(200);
    request
        .get("/status")
        .remote_address("198.51.100.1")
        .await
        .assert_status_code(429);
}

#[tokio::test]
async fn a_client_never_passes_for_an_allowed_address_by_its_key() {
    Config::set("http.rate_limit.allow_list", vec!["10.0.0.0/8", "partner"]).unwrap();
    Route::get("/orders", async |ctx: Context| ctx.response.send("ok")).rate_limit(
        RateLimit::per_minute(1).by(async |ctx: Context| {
            ctx.request
                .header("x-api-key")
                .unwrap_or_default()
                .to_string()
        }),
    );

    let request = TestRequest::new();
    let key = |key: &'static str| {
        request
            .get("/orders")
            .header("x-api-key", key)
            .remote_address("198.51.100.1")
    };

    key("10.0.0.0/8").await.assert_status_code(200);
    key("10.0.0.0/8").await.assert_status_code(429);
    key("partner").await.assert_status_code(200);
    key("partner").await.assert_status_code(200);
}

#[tokio::test]
async fn a_closure_of_the_server_that_panics_fails_the_request() {
    Server::rate_limit(RateLimit::per_minute(10).by(async |_: Context| -> String {
        panic!("the key failed");
    }));
    Route::get("/orders", async |ctx: Context| ctx.response.send("ok"));

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(500);
}

#[tokio::test]
async fn the_closures_run_within_and_past_the_limit() {
    static WITHIN: AtomicU64 = AtomicU64::new(0);
    static PAST: AtomicU64 = AtomicU64::new(0);

    Route::get("/orders", async |ctx: Context| ctx.response.send("ok")).rate_limit(
        RateLimit::per_minute(2)
            .on_exceeding(async |_: Context, key: String| {
                assert_eq!(key, "127.0.0.1");
                WITHIN.fetch_add(1, Ordering::SeqCst);
            })
            .on_exceeded(async |_: Context, _: String| {
                PAST.fetch_add(1, Ordering::SeqCst);
            }),
    );

    let request = TestRequest::new();

    for _ in 0..3 {
        request.get("/orders").await;
    }

    assert_eq!(WITHIN.load(Ordering::SeqCst), 2);
    assert_eq!(PAST.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_server_changes_the_limit_of_the_configuration() {
    Config::set("http.rate_limit.max", 1).unwrap();
    Server::rate_limit(RateLimit::per_minute(2).by(async |ctx: Context| {
        ctx.request
            .header("x-api-key")
            .unwrap_or_default()
            .to_string()
    }));
    orders();
    // A route takes what its limit does not change from the server.
    Route::get("/reports", async |ctx: Context| ctx.response.send("ok"))
        .rate_limit(RateLimit::per_minute(1).bucket("reports"));

    let request = TestRequest::new();
    let key = |url: &'static str, key: &'static str| request.get(url).header("x-api-key", key);

    key("/orders", "one").await.assert_status_code(200);
    key("/users", "one").await.assert_status_code(200);
    key("/orders", "one").await.assert_status_code(429);
    key("/orders", "two").await.assert_status_code(200);
    key("/reports", "three").await.assert_status_code(200);
    key("/reports", "three").await.assert_status_code(429);
    key("/reports", "four").await.assert_status_code(200);

    Server::rate_limit(RateLimit::none());

    for _ in 0..3 {
        key("/orders", "one")
            .await
            .assert_status_code(200)
            .assert_header_not_contains_key("x-ratelimit-limit");
    }
}

#[tokio::test]
async fn the_headers_follow_the_configuration() {
    Config::set("http.rate_limit.max", 1).unwrap();
    Config::set("http.rate_limit.enable_draft_spec", true).unwrap();
    Config::set("http.rate_limit.add_headers_on_exceeding.reset", false).unwrap();
    Config::set("http.rate_limit.add_headers.retry_after", false).unwrap();
    orders();

    let request = TestRequest::new();

    request
        .get("/orders")
        .await
        .assert_header_contains(json!({ "ratelimit-limit": "1", "ratelimit-remaining": "0" }))
        .assert_header_not_contains_key("ratelimit-reset")
        .assert_header_not_contains_key("x-ratelimit-limit");
    request
        .get("/orders")
        .await
        .assert_status_code(429)
        .assert_header_contains(json!({ "ratelimit-reset": "60" }))
        .assert_header_not_contains_key("retry-after");

    Config::set("http.rate_limit.enabled", false).unwrap();

    request
        .get("/orders")
        .await
        .assert_status_code(200)
        .assert_header_not_contains_key("ratelimit-limit");
}

#[tokio::test]
async fn an_error_of_the_method_keeps_the_headers() {
    Route::get("/fails", async |_: Context| -> Result<Response> {
        Err(Exception::new("the database is down"))
    });

    TestRequest::new()
        .get("/fails")
        .await
        .assert_status_code(500)
        .assert_header_contains(json!({ "x-ratelimit-remaining": "999" }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_requests_never_pass_the_limit() {
    Route::get("/orders", async |ctx: Context| ctx.response.send("ok"))
        .rate_limit(RateLimit::per_minute(10));

    let request = TestRequest::new();
    let mut tasks = tokio::task::JoinSet::new();

    for _ in 0..50 {
        let pending = request.get("/orders");

        tasks.spawn(async move { pending.await.status() });
    }

    let statuses = tasks.join_all().await;

    assert_eq!(statuses.iter().filter(|status| **status == 200).count(), 10);
    assert_eq!(statuses.iter().filter(|status| **status == 429).count(), 40);
}

#[cfg(feature = "cache")]
#[tokio::test]
async fn the_counters_may_live_in_a_store_of_the_cache() {
    Config::set("http.rate_limit.max", 2).unwrap();
    Config::set("http.rate_limit.store", "memory").unwrap();
    orders();

    let request = TestRequest::new();

    request.get("/orders").await.assert_status_code(200);
    request
        .get("/orders")
        .await
        .assert_header_contains(json!({ "x-ratelimit-remaining": "0", "x-ratelimit-reset": "60" }));
    request.get("/orders").await.assert_status_code(429);
}

#[tokio::test]
async fn a_store_that_does_not_exist_always_fails() {
    Config::set("http.rate_limit.store", "nowhere").unwrap();
    Config::set("http.rate_limit.skip_on_error", true).unwrap();
    orders();

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(500);
}

#[tokio::test]
async fn a_closure_of_the_server_runs_within_the_timeout() {
    Config::set("http.timeout", Duration::from_millis(50)).unwrap();
    Server::rate_limit(RateLimit::per_minute(10).by(async |_: Context| {
        tokio::time::sleep(Duration::from_secs(5)).await;

        "everybody".to_string()
    }));
    Route::get("/orders", async |ctx: Context| ctx.response.send("ok"));

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(503);
}

#[cfg(feature = "cache")]
#[tokio::test]
async fn a_store_that_is_off_always_fails() {
    Config::set("cache.stores.memory.enabled", false).unwrap();
    Config::set("http.rate_limit.store", "memory").unwrap();
    Config::set("http.rate_limit.skip_on_error", true).unwrap();
    orders();

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(500);
}

#[cfg(feature = "redis")]
mod redis {
    use athenna_cache::StoreConfig;

    use super::*;

    #[tokio::test]
    async fn the_servers_share_the_counters_in_redis() {
        let prefix = format!("test-{}", Uuid::new_v4());

        Config::set(
            "cache.stores.redis",
            StoreConfig::redis("redis://127.0.0.1:6382/3".into()).prefix(prefix),
        )
        .unwrap();
        Config::set("http.rate_limit.store", "redis").unwrap();
        Route::get("/orders", async |ctx: Context| ctx.response.send("ok"))
            .rate_limit(RateLimit::per_minute(10).exponential_backoff());

        let request = TestRequest::new();
        let mut tasks = tokio::task::JoinSet::new();

        for _ in 0..30 {
            let pending = request.get("/orders");

            tasks.spawn(async move { pending.await.status() });
        }

        let statuses = tasks.join_all().await;

        assert_eq!(statuses.iter().filter(|status| **status == 200).count(), 10);

        let response = request.get("/orders").await;
        let wait: u64 = response.header("retry-after").unwrap().parse().unwrap();

        response.assert_status_code(429);
        // The 31st request is the 21st past the limit: a year, the longest wait.
        assert_eq!(wait, 365 * 24 * 60 * 60);
    }

    #[tokio::test]
    async fn redis_down_fails_the_request_unless_it_is_skipped() {
        Config::set(
            "cache.stores.redis",
            StoreConfig::redis("redis://127.0.0.1:1/0".into()),
        )
        .unwrap();
        Config::set("http.rate_limit.store", "redis").unwrap();
        Route::get("/orders", async |ctx: Context| ctx.response.send("ok"));

        let request = TestRequest::new();

        request.get("/orders").await.assert_status_code(500);

        Config::set("http.rate_limit.skip_on_error", true).unwrap();

        request
            .get("/orders")
            .await
            .assert_status_code(200)
            .assert_header_not_contains_key("x-ratelimit-limit");
    }
}
