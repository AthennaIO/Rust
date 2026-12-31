//! `Route::fallback()`, which answers what no route and no file of `public/` has.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;

/// A folder of `public/` with `app.js` and `.env`, deleted at the end of the test.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn public() -> Folder {
    let root = std::env::temp_dir().join(format!("athenna-fallback-{}", Uuid::new_v4()));

    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("app.js"), "console.log('Ana')").unwrap();
    std::fs::write(root.join(".env"), "KEY=1").unwrap();
    Config::set("http.static_files.root", root.to_str().unwrap()).unwrap();

    Folder(root)
}

async fn app(ctx: Context) -> Result<Response> {
    ctx.response
        .send(json!({ "page": "app", "route": ctx.request.route_url() }))
}

#[tokio::test]
async fn a_route_then_a_file_then_the_fallback_answer() {
    let _public = public();
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    Route::fallback(app).middleware(async |ctx: Context| {
        ctx.response.header("X-Fallback", "yes");

        Ok(())
    });

    let request = TestRequest::new();

    request
        .get("/orders")
        .await
        .assert_body_deep_equal(json!([]))
        .assert_header_not_contains_key("x-fallback");
    request
        .get("/public/app.js")
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({ "content-type": "text/javascript; charset=utf-8" }));

    // Any other path, also under the folder of the files, and of any depth.
    for path in ["/", "/settings/profile", "/public/missing.js"] {
        request
            .get(path)
            .await
            .assert_status_code(200)
            .assert_header_contains(json!({ "x-fallback": "yes" }))
            .assert_body_deep_equal(json!({ "page": "app", "route": "/{fallback}" }));
    }

    request
        .head("/settings")
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({ "x-fallback": "yes" }));

    // Another method answers 404 without the fallback and its middlewares.
    request
        .post("/settings")
        .body(json!({}))
        .await
        .assert_status_code(404)
        .assert_header_not_contains_key("x-fallback");
}

#[tokio::test]
async fn a_denied_file_stays_403() {
    let _public = public();
    Config::set("http.static_files.dotfiles", "deny").unwrap();
    Route::fallback(app);

    TestRequest::new()
        .get("/public/.env")
        .await
        .assert_status_code(403);
}

#[tokio::test]
async fn the_fallback_of_a_group_answers_under_its_prefix() {
    Route::fallback(app);
    Route::group(|| {
        Route::fallback(async |ctx: Context| {
            ctx.response
                .send(json!({ "page": "admin", "route": ctx.request.route_url() }))
        });
    })
    .prefix("/admin")
    .middleware(async |ctx: Context| {
        ctx.response.header("X-Admin", "yes");

        Ok(())
    });
    Route::group(|| {
        Route::fallback(async |ctx: Context| {
            ctx.response
                .send(json!({ "team": ctx.request.param::<String>("team")? }))
        });
    })
    .prefix("/teams/:team");

    let request = TestRequest::new();

    request
        .get("/admin/users/7")
        .await
        .assert_header_contains(json!({ "x-admin": "yes" }))
        .assert_body_deep_equal(json!({ "page": "admin", "route": "/admin/{fallback}" }));
    request
        .get("/admin")
        .await
        .assert_body_contains(json!({ "page": "admin" }));
    // `/administrator` is not under `/admin`.
    request
        .get("/administrator")
        .await
        .assert_header_not_contains_key("x-admin")
        .assert_body_contains(json!({ "page": "app" }));
    request
        .get("/teams/acme/settings")
        .await
        .assert_body_deep_equal(json!({ "team": "acme" }));
}

#[tokio::test]
async fn two_fallbacks_of_one_prefix_are_a_mistake() {
    Route::fallback(app);
    Route::fallback(app);

    let error = Route::register().unwrap_err();

    assert_eq!(error.code, "E_ROUTE_DEFINITION");
    assert!(
        error
            .message
            .contains("two fallbacks answer the paths under /"),
        "{}",
        error.message
    );
}

#[tokio::test]
async fn the_lists_show_the_fallback_and_the_docs_leave_it_out() {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    Route::group(|| {
        Route::fallback(app);
    })
    .prefix("/admin");

    let listed: Vec<String> = Route::list()
        .into_iter()
        .map(|route| format!("{} {}", route.methods.join("|"), route.url))
        .collect();

    assert_eq!(listed, ["GET|HEAD /orders", "GET|HEAD /admin/{fallback}"]);

    let document = Server::get_swagger();

    assert!(document["paths"]["/orders"].is_object());
    assert_eq!(document["paths"].as_object().unwrap().len(), 1);
}

#[tokio::test]
async fn the_rate_limit_counts_a_fallback_once() {
    Config::set("http.rate_limit.max", 1).unwrap();
    Route::fallback(app);

    let request = TestRequest::new();

    request
        .get("/settings")
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({ "x-ratelimit-remaining": "0" }));
    request.get("/settings").await.assert_status_code(429);
}

#[tokio::test]
async fn the_parameters_of_a_fallback_are_read_as_the_ones_of_a_route() {
    Route::group(|| {
        Route::fallback(async |ctx: Context| {
            ctx.response
                .send(json!({ "team": ctx.request.param::<String>("team")? }))
        });
    })
    .prefix("/teams/:team");
    Route::group(|| {
        Route::fallback(async |ctx: Context| ctx.response.send(json!({ "team": "admin" })));
    })
    .prefix("/teams/admin");

    let request = TestRequest::new();

    request
        .get("/teams/a%20b/settings")
        .await
        .assert_body_deep_equal(json!({ "team": "a b" }));
    // A fixed prefix wins over a parameter of the same size.
    request
        .get("/teams/admin/settings")
        .await
        .assert_body_deep_equal(json!({ "team": "admin" }));
    request
        .get("/teams/%zz/settings")
        .await
        .assert_status_code(400);
    request
        .get(&format!("/teams/{}/settings", "a".repeat(101)))
        .await
        .assert_status_code(414);
}
