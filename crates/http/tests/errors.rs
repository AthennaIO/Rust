//! The answer of a request that failed.
#![allow(clippy::unwrap_used, clippy::panic)]

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::ExceptionHandler;
use athenna_http::prelude::*;

#[tokio::test]
async fn an_error_of_500_or_more_hides_its_message_outside_debug_mode() {
    Config::set("app.debug", false).unwrap();
    Route::get("/internal", async |_: Context| {
        Err(Exception::new("password=hunter2 failed").details(["the secret"]))
    });
    Route::get("/failure", async |_: Context| {
        Err(Exception::new("the bank did not answer").status(503))
    });
    Route::get("/missing", async |_: Context| {
        Err(NotFoundException::new("The order was not found.")
            .other_infos(json!({ "sql": "select" })))
    });

    let request = TestRequest::new();
    let hidden = json!({
        "status": 500,
        "code": "E_INTERNAL_SERVER",
        "name": "InternalServerException",
        "message": "An internal server exception has occurred.",
    });

    request
        .get("/internal")
        .await
        .assert_status_code(500)
        .assert_body_deep_equal(hidden);
    request
        .get("/failure")
        .await
        .assert_status_code(503)
        .assert_body_contains(json!({ "status": 503, "code": "E_INTERNAL_SERVER" }))
        .assert_body_not_contains(json!({ "message": "the bank did not answer" }));
    request
        .get("/missing")
        .await
        .assert_status_code(404)
        .assert_body_not_contains_key("other_infos")
        .assert_body_contains(json!({ "message": "The order was not found." }));
}

#[tokio::test]
async fn an_error_of_http_is_written_for_the_client_and_shows_its_message() {
    Config::set("app.debug", false).unwrap();
    Route::get("/unavailable", async |_: Context| {
        Err(
            ServiceUnavailableException::new("We are upgrading. Back in a minute.")
                .help("Try again later.")
                .other_infos(json!({ "host": "db-1" })),
        )
    });
    Route::get("/gateway", async |_: Context| {
        Err(BadGatewayException::new("The bank did not answer."))
    });

    let request = TestRequest::new();

    request
        .get("/unavailable")
        .await
        .assert_status_code(503)
        .assert_body_deep_equal(json!({
            "status": 503,
            "code": "E_SERVICE_UNAVAILABLE_ERROR",
            "name": "ServiceUnavailableException",
            "message": "We are upgrading. Back in a minute.",
            "help": "Try again later.",
        }));
    request
        .get("/gateway")
        .await
        .assert_status_code(502)
        .assert_body_contains(json!({ "message": "The bank did not answer." }));
}

#[tokio::test]
async fn debug_mode_shows_everything() {
    Config::set("app.debug", true).unwrap();
    Route::get("/internal", async |_: Context| {
        Err(Exception::new("it failed").other_infos(json!({ "sql": "select" })))
    });

    TestRequest::new()
        .get("/internal")
        .await
        .assert_status_code(500)
        .assert_body_contains(json!({ "message": "it failed", "other_infos": { "sql": "select" } }))
        .assert_body_contains_key("location");
}

#[tokio::test]
async fn a_panic_becomes_a_500_and_the_server_goes_on() {
    Config::set("app.debug", false).unwrap();
    Route::get("/panic", async |_: Context| -> Result<Response> {
        panic!("the method broke")
    });
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));

    let request = TestRequest::new();

    request
        .get("/panic")
        .await
        .assert_status_code(500)
        .assert_body_contains(json!({ "code": "E_INTERNAL_SERVER" }));
    request.get("/health").await.assert_status_code(200);
}

struct Handler;

impl ExceptionHandler for Handler {
    async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
        if ctx.error.code == "E_NOT_FOUND_ERROR" {
            return ctx.response.status(404).html("<h1>Not here</h1>");
        }

        HttpExceptionHandler.handle(ctx).await
    }
}

#[tokio::test]
async fn a_project_registers_its_own_handler() {
    HttpKernel::register_exception_handler(Handler);
    Route::get("/forbidden", async |ctx: Context| {
        ctx.response
            .header("X-Before", 1)
            .header("Content-Disposition", "attachment; filename=\"a.csv\"");

        Err(ForbiddenException::new("No."))
    });

    let request = TestRequest::new();
    let missing = request.get("/missing").await;

    missing.assert_status_code(404);
    assert_eq!(missing.text(), "<h1>Not here</h1>");
    request
        .get("/forbidden")
        .await
        .assert_status_code(403)
        // What was written before the error stays, as a header of a middleware, except
        // the ones of the old body.
        .assert_header_contains(json!({ "x-before": "1" }))
        .assert_header_not_contains_key("content-disposition")
        .assert_body_contains(json!({ "code": "E_FORBIDDEN_ERROR" }));
}

struct Broken;

impl ExceptionHandler for Broken {
    async fn handle(&self, _: ErrorContext) -> Result<Response> {
        Err(Exception::new("the handler broke"))
    }
}

#[tokio::test]
async fn a_handler_that_fails_answers_a_plain_500() {
    HttpKernel::register_exception_handler(Broken);
    Route::get("/forbidden", async |_: Context| {
        Err(ForbiddenException::new("No."))
    });

    TestRequest::new()
        .get("/forbidden")
        .await
        .assert_status_code(500)
        .assert_body_deep_equal(json!({
            "status": 500,
            "code": "E_INTERNAL_SERVER",
            "name": "InternalServerException",
            "message": "An internal server exception has occurred.",
        }));
}
