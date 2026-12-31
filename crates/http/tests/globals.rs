//! The structs with `global` run in every request. They are in their own file, since
//! they are registered for the whole program.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_http::prelude::*;

/// Runs second: the globals run by their name.
#[middleware(global, name = "b-second")]
pub struct Second;

impl Middleware for Second {
    async fn handle(&self, ctx: Context) -> Result<()> {
        let first = ctx.data.get::<String>("trail")?;

        ctx.data.set("trail", format!("{first} second"));

        Ok(())
    }
}

/// Runs first.
#[middleware(global, name = "a-first", singleton)]
pub struct First;

impl Middleware for First {
    async fn handle(&self, ctx: Context) -> Result<()> {
        ctx.data.set("trail", "first".to_string());

        Ok(())
    }
}

/// Wraps every answer.
#[interceptor(global)]
pub struct Wrap;

impl Interceptor for Wrap {
    async fn intercept(&self, ctx: Context) -> Result<Value> {
        Ok(json!({ "data": ctx.response.body() }))
    }
}

#[tokio::test]
async fn global_structs_run_in_every_request_by_their_name() {
    Server::middleware(async |ctx: Context| {
        ctx.response.header("X-Server", "first of all");

        Ok(())
    });
    Route::get("/orders", async |ctx: Context| {
        let trail = ctx.data.get::<String>("trail")?;

        ctx.response.send(json!({ "trail": *trail }))
    });

    let request = TestRequest::new();

    request
        .get("/orders")
        .await
        .assert_header_contains(json!({ "x-server": "first of all" }))
        .assert_body_deep_equal(json!({ "data": { "trail": "first second" } }));
    request
        .get("/missing")
        .await
        .assert_status_code(404)
        .assert_body_contains(json!({ "data": { "code": "E_NOT_FOUND_ERROR" } }));
}

#[tokio::test]
async fn a_route_does_not_name_a_global_struct() {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).middleware("a-first");

    let error = Route::register().unwrap_err();

    assert!(
        error.details[0]
            .as_str()
            .is_some_and(|detail| detail.contains("the middleware `a-first`, which does not exist")),
        "{:?}",
        error.details
    );
}
