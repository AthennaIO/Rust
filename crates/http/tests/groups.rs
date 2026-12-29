//! Groups, prefixes, names and the mistakes of the routes.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_http::prelude::*;

async fn ok(ctx: Context) -> Result<Response> {
    ctx.response
        .send(json!({ "route": ctx.request.route_url() }))
}

#[tokio::test]
async fn groups_put_their_prefixes_from_the_outside_in() {
    Route::group(|| {
        Route::get("/orders", ok).name("orders.index");
        Route::get("/", ok);

        Route::group(|| {
            Route::get("report", ok)
                .prefix("monthly")
                .name("admin.report");
        })
        .prefix("/admin/");
    })
    .prefix("v1");
    Route::get("*", ok);

    let routes: Vec<(String, Option<String>)> = Route::list()
        .into_iter()
        .map(|route| (route.url, route.name))
        .collect();

    assert_eq!(
        routes,
        [
            ("/v1/orders".to_string(), Some("orders.index".to_string())),
            ("/v1".to_string(), None),
            (
                "/v1/admin/monthly/report".to_string(),
                Some("admin.report".to_string())
            ),
            ("/*".to_string(), None),
        ]
    );

    let request = TestRequest::new();

    request
        .get("/v1/admin/monthly/report")
        .await
        .assert_status_code(200);
    request
        .get("/v1")
        .await
        .assert_body_deep_equal(json!({ "route": "/v1" }));
    request
        .get("/")
        .await
        .assert_body_deep_equal(json!({ "route": "/*" }));
    request
        .get("/anything/else")
        .await
        .assert_body_deep_equal(json!({ "route": "/*" }));
}

#[tokio::test]
async fn a_group_whose_closure_panics_is_closed() {
    let panicked = std::panic::catch_unwind(|| {
        Route::group(|| panic!("the routes file broke"));
    });

    assert!(panicked.is_err());

    Route::get("/after", ok);
    Route::group(|| {}).prefix("/v2");

    TestRequest::new()
        .get("/after")
        .await
        .assert_status_code(200);
}

#[tokio::test]
async fn register_gives_every_mistake_at_once() {
    Route::get("/users/:id", ok);
    Route::get("/users/:slug", ok);
    Route::get("/date/:year-:month", ok);
    Route::any("/users/:other", ok);

    let error = Route::register().unwrap_err();

    assert_eq!(error.code, "E_ROUTE_DEFINITION");
    assert_eq!(error.details.len(), 3, "{:?}", error.details);
    assert!(
        error
            .message
            .contains("the route GET, HEAD /users/:slug has the same path as /users/:id")
    );
    assert!(
        error
            .message
            .contains("the route HEAD, GET /users/:other has the same path as /users/:id")
    );
    assert!(error.message.contains("`:year-:month`"));
}
