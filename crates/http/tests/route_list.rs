//! `route:list`, and what `Route::list()` says runs around each route.
#![allow(clippy::unwrap_used, clippy::missing_errors_doc)]

use athenna_artisan::{Artisan, CommandLogger};
use athenna_common::prelude::*;
use athenna_http::prelude::*;

/// A middleware that routes use by its name.
#[middleware(name = "auth")]
pub struct Authenticate;

impl Middleware for Authenticate {
    async fn handle(&self, _: Context) -> Result<()> {
        Ok(())
    }
}

/// A global middleware with a name.
#[middleware(global, name = "stamp")]
pub struct Stamp;

impl Middleware for Stamp {
    async fn handle(&self, _: Context) -> Result<()> {
        Ok(())
    }
}

/// A global interceptor named by its struct.
#[interceptor(global)]
pub struct Wrap;

impl Interceptor for Wrap {
    async fn intercept(&self, ctx: Context) -> Result<Value> {
        Ok(json!({ "data": ctx.response.body() }))
    }
}

/// A struct without an attribute, given to the route as a value.
pub struct Audit;

impl Terminator for Audit {
    async fn terminate(&self, _: Context) -> Result<()> {
        Ok(())
    }
}

async fn log_request(_: Context) -> Result<()> {
    Ok(())
}

fn routes() {
    Server::middleware(async |_: Context| Ok(()));

    Route::group(|| {
        Route::get("/admin/orders", async |ctx: Context| {
            ctx.response.send("orders")
        })
        .name("admin.orders")
        .middleware(log_request)
        .terminator(Audit)
        .rate_limit(RateLimit::per_minute(60));
    })
    .middleware("auth");

    Route::post("/orders", async |ctx: Context| ctx.response.send("created"));
}

#[test]
fn each_route_names_what_runs_around_it_in_order() {
    routes();

    let routes = Route::list();

    assert_eq!(
        routes[0].middlewares.middlewares,
        ["closure", "stamp", "auth", "log_request", "RateLimit"]
    );
    assert_eq!(routes[0].middlewares.interceptors, ["wrap"]);
    assert_eq!(routes[0].middlewares.terminators, ["Audit"]);

    // The global ones run in every route.
    assert_eq!(routes[1].middlewares.middlewares, ["closure", "stamp"]);
    assert_eq!(routes[1].middlewares.interceptors, ["wrap"]);
    assert!(routes[1].middlewares.terminators.is_empty());
}

#[tokio::test]
async fn route_list_shows_a_table_of_the_routes() {
    routes();

    let logger = CommandLogger::fake();

    Artisan::call("route:list").await.unwrap();

    let output = Color::remove_colors(&logger.output());

    assert!(output.contains("[ LISTING ROUTES ]"), "{output}");
    assert!(output.contains("GET|HEAD"), "{output}");
    assert!(output.contains("/admin/orders"), "{output}");
    assert!(output.contains("admin.orders"), "{output}");
    assert!(output.contains("Not defined"), "{output}");
    assert!(output.contains("closure"), "{output}");
    assert!(!output.contains("Middlewares"), "{output}");
}

#[tokio::test]
async fn route_list_filters_and_shows_the_middlewares_with_verbose() {
    routes();

    let logger = CommandLogger::fake();

    Artisan::call("route:list -v --path=/admin --handler=closure")
        .await
        .unwrap();

    let output = Color::remove_colors(&logger.output());

    assert!(output.contains("Middlewares"), "{output}");
    assert!(output.contains("log_request"), "{output}");
    assert!(output.contains("RateLimit"), "{output}");
    assert!(output.contains("Audit"), "{output}");
    assert!(!output.contains("POST"), "{output}");
}
