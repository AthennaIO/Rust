//! What runs around the method: middlewares, interceptors and terminators.
#![allow(clippy::unwrap_used, clippy::missing_errors_doc)]

use std::sync::Mutex;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_ioc::prelude::*;

/// What the terminators saw, since they run after the answer.
static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn seen() -> Vec<String> {
    std::mem::take(&mut *SEEN.lock().unwrap())
}

/// A middleware that writes its name in `trail`, so the method tells the order.
fn step(name: &'static str) -> impl Middleware {
    move |ctx: Context| async move {
        let trail = ctx
            .data
            .get::<String>("trail")
            .map(|trail| trail.to_string())
            .unwrap_or_default();

        ctx.data.set("trail", format!("{trail}{name} "));

        Ok(())
    }
}

async fn trail(ctx: Context) -> Result<Response> {
    let trail = ctx.data.get::<String>("trail")?;

    ctx.response.send(trail.trim_end())
}

/// Says hello, for `AuthMiddleware`.
#[service]
pub struct Greeter;

impl Greeter {
    /// The text of the hello.
    pub fn hello(&self) -> &'static str {
        "hello"
    }
}

/// A named middleware with a service in its fields.
#[middleware(name = "auth")]
pub struct AuthMiddleware {
    greeter: Inject<Greeter>,
}

impl Middleware for AuthMiddleware {
    async fn handle(&self, ctx: Context) -> Result<()> {
        let Some(token) = ctx.request.header("authorization") else {
            return Err(UnauthorizedException::new("Send a token."));
        };

        ctx.data.set("token", token.to_string());
        ctx.response.header("X-Greeting", self.greeter.hello());

        Ok(())
    }
}

/// Its name is the one of the struct, in snake case.
#[middleware]
pub struct VersionHeader;

impl Middleware for VersionHeader {
    async fn handle(&self, ctx: Context) -> Result<()> {
        ctx.response.header("X-Version", "1.0.0");

        Ok(())
    }
}

/// The envelope of every answer of an API.
#[interceptor(name = "envelope")]
pub struct Envelope;

impl Interceptor for Envelope {
    async fn intercept(&self, ctx: Context) -> Result<Value> {
        Ok(json!({ "status": ctx.response.status_code(), "data": ctx.response.body() }))
    }
}

/// Writes what it saw after the answer.
#[terminator(name = "audit")]
pub struct Audit;

impl Terminator for Audit {
    async fn terminate(&self, ctx: Context) -> Result<()> {
        SEEN.lock().unwrap().push(format!(
            "{} {}",
            ctx.request.base_url(),
            ctx.response.status_code()
        ));

        Ok(())
    }
}

#[tokio::test]
async fn middlewares_run_from_the_outer_group_to_the_route_in_the_order_given() {
    Route::group(|| {
        Route::group(|| {
            Route::get("/orders", trail)
                .middleware(step("route"))
                .middleware(step("route2"));
        })
        .middleware(step("inner"))
        .middleware(step("inner2"));
    })
    .middleware(step("outer"))
    .middleware(step("outer2"));
    Server::middleware(step("server"));

    let response = TestRequest::new().get("/orders").await;

    response.assert_status_code(200);
    assert_eq!(
        response.text(),
        "server outer outer2 inner inner2 route route2"
    );
}

#[tokio::test]
async fn a_name_finds_the_struct_of_the_attribute_and_its_services() {
    Route::get("/orders", async |ctx: Context| {
        let token = ctx.data.get::<String>("token")?;

        ctx.response.send(json!({ "token": *token }))
    })
    .middleware("auth")
    .middleware("version_header");

    let request = TestRequest::new();

    request
        .get("/orders")
        .await
        .assert_status_code(401)
        .assert_body_contains(json!({ "message": "Send a token." }));
    request
        .get("/orders")
        .header("Authorization", "Bearer 1")
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({ "x-greeting": "hello", "x-version": "1.0.0" }))
        .assert_body_contains(json!({ "token": "Bearer 1" }));
}

#[tokio::test]
async fn a_name_that_does_not_exist_is_a_mistake_of_the_routes() {
    Route::get("/orders", trail).middleware("missing");
    Route::get("/users", trail)
        .interceptor("nope")
        .terminator("never");

    let error = Route::register().unwrap_err();

    assert_eq!(error.code, "E_ROUTE_DEFINITION");
    assert_eq!(
        json!(error.details),
        json!([
            "the route GET, HEAD /orders uses the middleware `missing`, which does not exist: give it to a struct with `#[middleware(name = \"missing\")]`",
            "the route GET, HEAD /users uses the interceptor `nope`, which does not exist: give it to a struct with `#[interceptor(name = \"nope\")]`",
            "the route GET, HEAD /users uses the terminator `never`, which does not exist: give it to a struct with `#[terminator(name = \"never\")]`",
        ])
    );
}

#[tokio::test]
async fn a_middleware_that_answers_stops_the_request() {
    Route::get("/orders", async |_: Context| -> Result<Response> {
        panic!("the method does not run")
    })
    .middleware(async |ctx: Context| {
        ctx.response
            .status(402)
            .send(json!({ "message": "Pay first." }))?;

        Ok(())
    })
    .middleware(async |_: Context| -> Result<()> { panic!("the next one does not run") })
    .interceptor("envelope");

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(402)
        .assert_body_deep_equal(json!({ "status": 402, "data": { "message": "Pay first." } }));
}

#[tokio::test]
async fn the_data_of_a_route_is_in_the_context_before_the_middlewares() {
    Route::post("/orders", trail)
        .data("permission", "orders:write".to_string())
        .middleware(async |ctx: Context| {
            let permission = ctx.data.get::<String>("permission")?;

            if *permission != "orders:write" {
                return Err(ForbiddenException::new("No."));
            }

            ctx.data.set("trail", format!("can {permission}"));

            Ok(())
        });

    let response = TestRequest::new().post("/orders").await;

    response.assert_status_code(200);
    assert_eq!(response.text(), "can orders:write");
}

#[tokio::test]
async fn the_middlewares_of_the_server_run_without_a_route() {
    Server::middleware(async |ctx: Context| {
        ctx.response.header("X-Seen", "yes");

        Ok(())
    });
    Server::intercept(async |ctx: Context| Ok(json!({ "error": ctx.response.body()["code"] })));

    TestRequest::new()
        .get("/missing")
        .await
        .assert_status_code(404)
        .assert_header_contains(json!({ "x-seen": "yes" }))
        .assert_body_deep_equal(json!({ "error": "E_NOT_FOUND_ERROR" }));
}

#[tokio::test]
async fn an_error_before_the_middlewares_skips_them_but_not_the_interceptors() {
    Config::set("http.body_limit", 4).unwrap();
    Route::post("/orders", trail)
        .middleware(async |_: Context| -> Result<()> { panic!("it does not run") })
        .interceptor("envelope");

    TestRequest::new()
        .post("/orders")
        .body(json!({ "name": "Ana" }))
        .await
        .assert_status_code(413)
        .assert_body_contains(
            json!({ "status": 413, "data": { "code": "E_PAYLOAD_TOO_LARGE_ERROR" } }),
        );
}

#[tokio::test]
async fn interceptors_change_a_body_with_a_value_and_pass_the_others() {
    Route::group(|| {
        Route::get("/orders", async |ctx: Context| {
            ctx.response.send(json!([1]))
        });
        Route::get("/text", async |ctx: Context| ctx.response.send("Hello"));
        Route::get("/bytes", async |ctx: Context| {
            ctx.response.send_bytes(vec![1, 2], "image/png")
        });
        Route::get("/empty", async |ctx: Context| {
            ctx.response.status(204).send(())
        });
    })
    .interceptor("envelope");
    Route::get("/shout", async |ctx: Context| ctx.response.send("hello")).interceptor(
        async |ctx: Context| {
            Ok(json!(
                ctx.response
                    .body()
                    .as_str()
                    .unwrap_or_default()
                    .to_uppercase()
            ))
        },
    );

    let request = TestRequest::new();

    request
        .get("/orders")
        .await
        .assert_body_deep_equal(json!({ "status": 200, "data": [1] }))
        .assert_header_contains(json!({ "content-type": "application/json; charset=utf-8" }));
    request
        .get("/text")
        .await
        .assert_body_deep_equal(json!({ "status": 200, "data": "Hello" }))
        .assert_header_contains(json!({ "content-type": "application/json; charset=utf-8" }));
    let shout = request.get("/shout").await;

    assert_eq!(shout.text(), "HELLO");
    shout.assert_header_contains(json!({ "content-type": "text/plain; charset=utf-8" }));
    assert_eq!(request.get("/bytes").await.bytes(), vec![1, 2]);
    request
        .get("/empty")
        .await
        .assert_status_code(204)
        .assert_body_deep_equal(json!(null));
}

#[tokio::test]
async fn an_interceptor_that_fails_gives_the_error_to_the_handler_and_the_others_run_again() {
    Route::get("/orders", async |ctx: Context| {
        ctx.response.send(json!([1]))
    })
    .interceptor(async |ctx: Context| {
        if ctx.response.status_code() == 200 {
            return Err(UnprocessableEntityException::new("Not like this."));
        }

        Ok(ctx.response.body())
    })
    .interceptor("envelope");
    Route::get("/always", async |ctx: Context| {
        ctx.response.send(json!([1]))
    })
    .interceptor(async |_: Context| -> Result<Value> {
        Err(UnprocessableEntityException::new("Never."))
    });

    let request = TestRequest::new();

    request
        .get("/orders")
        .await
        .assert_status_code(422)
        .assert_body_contains(json!({ "status": 422, "data": { "message": "Not like this." } }));
    request
        .get("/always")
        .await
        .assert_status_code(422)
        .assert_body_contains(json!({ "message": "Never." }));
}

#[tokio::test]
async fn terminators_run_after_the_answer_and_see_it() {
    Route::get("/orders", async |ctx: Context| {
        ctx.response.status(201).send(json!({}))
    })
    .terminator("audit")
    .terminator(async |ctx: Context| {
        let took = ctx.response.response_time();

        assert_eq!(
            took,
            ctx.response.response_time(),
            "the time stops with the answer"
        );
        SEEN.lock().unwrap().push("closure".to_string());

        Err(Exception::new("a terminator that fails changes nothing"))
    });
    Server::terminate(async |_: Context| {
        SEEN.lock().unwrap().push("server".to_string());

        Ok(())
    });

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(201);
    assert_eq!(seen(), ["server", "/orders 201", "closure"]);

    TestRequest::new()
        .get("/missing")
        .await
        .assert_status_code(404);
    assert_eq!(seen(), ["server"]);
}

#[tokio::test]
async fn a_middleware_that_panics_becomes_a_500() {
    Config::set("app.debug", false).unwrap();
    Route::get("/orders", trail)
        .middleware(async |_: Context| -> Result<()> { panic!("it broke") });

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(500)
        .assert_body_contains(json!({ "code": "E_INTERNAL_SERVER" }))
        .assert_body_not_contains("it broke");
}

/// Answers an error with the data of the request.
struct DataHandler;

impl athenna_http::ExceptionHandler for DataHandler {
    async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
        let account = ctx.data.get::<String>("account")?;

        ctx.response
            .status(ctx.error.status)
            .send(json!({ "account": *account }))
    }
}

#[tokio::test]
async fn every_step_of_a_request_shares_its_data_and_its_body() {
    HttpKernel::register_exception_handler(DataHandler);
    Route::post("/orders", async |ctx: Context| {
        let account = ctx.data.get::<String>("account")?;

        ctx.response.send(json!({ "account": *account }))
    })
    .middleware(async |ctx: Context| {
        ctx.data.set("account", "lima".to_string());

        Ok(())
    })
    .interceptor(async |ctx: Context| {
        let account = ctx.data.get::<String>("account")?;

        // The body of the request is still there.
        Ok(json!({ "account": *account, "name": ctx.request.body()["name"] }))
    })
    .terminator(async |ctx: Context| {
        SEEN.lock()
            .unwrap()
            .push(ctx.data.get::<String>("account")?.to_string());

        Ok(())
    });
    Route::get("/fails", async |_: Context| -> Result<Response> {
        Err(ForbiddenException::new("No."))
    })
    .middleware(async |ctx: Context| {
        ctx.data.set("account", "ana".to_string());

        Ok(())
    });

    let request = TestRequest::new();

    request
        .post("/orders")
        .body(json!({ "name": "Ana" }))
        .await
        .assert_body_deep_equal(json!({ "account": "lima", "name": "Ana" }));
    assert_eq!(seen(), ["lima"]);
    request
        .get("/fails")
        .await
        .assert_status_code(403)
        .assert_body_deep_equal(json!({ "account": "ana" }));
}

/// A middleware given as a value, that writes its name in `trail`.
struct Step(&'static str);

impl Middleware for Step {
    async fn handle(&self, ctx: Context) -> Result<()> {
        step(self.0).handle(ctx).await
    }
}

/// An interceptor given as a value, that puts the body inside its name.
struct Wrap(&'static str);

impl Interceptor for Wrap {
    async fn intercept(&self, ctx: Context) -> Result<Value> {
        Ok(json!({ self.0: ctx.response.body() }))
    }
}

/// A terminator given as a value, that writes its name in `SEEN`.
struct Note(&'static str);

impl Terminator for Note {
    async fn terminate(&self, _: Context) -> Result<()> {
        SEEN.lock().unwrap().push(self.0.to_string());

        Ok(())
    }
}

#[tokio::test]
async fn structs_given_as_values_run_from_the_outer_group_to_the_route() {
    Route::group(|| {
        Route::group(|| {
            Route::get("/orders", trail)
                .middleware(Step("route"))
                .interceptor(Wrap("route"))
                .terminator(Note("route"));
        })
        .middleware(Step("inner"))
        .interceptor(Wrap("inner"))
        .terminator(Note("inner"));
    })
    .middleware(Step("outer"))
    .interceptor(Wrap("outer"))
    .terminator(Note("outer"));

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "route": { "inner": { "outer": "outer inner route" } } }));
    assert_eq!(seen(), ["outer", "inner", "route"]);
}

fn push(text: impl Into<String>) {
    SEEN.lock().unwrap().push(text.into());
}

/// A middleware that writes what it saw before and after `ctx.next()`.
fn around(name: &'static str) -> impl Middleware {
    move |ctx: Context| async move {
        push(format!("{name} before"));

        ctx.next().await;

        push(format!(
            "{name} after {} {}",
            ctx.response.status_code(),
            ctx.response.body()
        ));

        Ok(())
    }
}

#[tokio::test]
async fn the_code_after_next_runs_when_the_method_answered() {
    Route::get("/orders", async |ctx: Context| {
        push("method");

        ctx.response.status(201).send(json!({ "id": 1 }))
    })
    .middleware(around("outer"))
    .middleware(around("inner"))
    .interceptor("envelope");

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(201)
        .assert_body_deep_equal(json!({ "status": 201, "data": { "id": 1 } }));
    assert_eq!(
        seen(),
        [
            "outer before",
            "inner before",
            "method",
            r#"inner after 201 {"id":1}"#,
            r#"outer after 201 {"id":1}"#,
        ]
    );
}

#[tokio::test]
async fn an_error_of_the_method_is_the_answer_when_next_comes_back() {
    Route::get("/orders/:id", async |_: Context| -> Result<Response> {
        Err(NotFoundException::new("The order was not found."))
    })
    .middleware(around("auth"));

    TestRequest::new()
        .get("/orders/7")
        .await
        .assert_status_code(404);
    assert_eq!(
        seen()[1],
        r#"auth after 404 {"status":404,"code":"E_NOT_FOUND_ERROR","name":"NotFoundException","message":"The order was not found."}"#
    );
}

#[tokio::test]
async fn a_panic_of_the_method_is_a_500_that_the_middleware_sees() {
    Config::set("app.debug", false).unwrap();
    Route::get("/orders", async |_: Context| -> Result<Response> {
        panic!("it broke")
    })
    .middleware(around("auth"));

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(500)
        .assert_body_contains(json!({ "code": "E_INTERNAL_SERVER" }))
        .assert_body_not_contains("it broke");
    assert!(seen()[1].starts_with("auth after 500"));
}

#[tokio::test]
async fn an_error_after_next_takes_the_place_of_the_answer() {
    Route::post("/orders", async |ctx: Context| {
        ctx.response.status(201).send(json!({}))
    })
    .middleware(async |ctx: Context| -> Result<()> {
        ctx.response.header("X-Request", "7");

        ctx.next().await;

        Err(BadRequestException::new("The order was not saved."))
    });

    TestRequest::new()
        .post("/orders")
        .await
        .assert_status_code(400)
        .assert_header_contains(json!({ "x-request": "7" }))
        .assert_body_contains(json!({ "message": "The order was not saved." }));
}

tokio::task_local! {
    static ACCOUNT: String;
}

#[tokio::test]
async fn a_scope_opened_around_next_covers_the_method() {
    Route::get("/orders", async |ctx: Context| {
        ctx.response
            .send(ACCOUNT.try_with(Clone::clone).unwrap_or_default())
    })
    .middleware(async |ctx: Context| -> Result<()> {
        ACCOUNT.scope("acme".to_string(), ctx.next()).await;

        Ok(())
    });

    let response = TestRequest::new().get("/orders").await;

    response.assert_status_code(200);
    assert_eq!(response.text(), "acme");
}

/// A copy of a context kept after its middleware returned.
static KEPT: Mutex<Option<Context>> = Mutex::new(None);

#[tokio::test]
async fn next_runs_the_rest_only_once() {
    Route::get("/orders", async |ctx: Context| {
        push("method");

        ctx.response.send(json!([]))
    })
    .middleware(async |ctx: Context| -> Result<()> {
        ctx.next().await;
        ctx.next().await;

        Ok(())
    })
    .middleware(async |ctx: Context| -> Result<()> {
        *KEPT.lock().unwrap() = Some(ctx);

        Ok(())
    })
    .middleware(async |ctx: Context| -> Result<()> {
        let unpolled = ctx.next();

        drop(unpolled);

        Ok(())
    });

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(200);
    assert_eq!(seen(), ["method"]);

    let kept = KEPT.lock().unwrap().take().unwrap();

    kept.next().await;
    assert!(seen().is_empty());
}

#[tokio::test]
async fn an_answer_before_next_skips_the_method() {
    Route::get("/orders", async |ctx: Context| {
        push("method");

        ctx.response.send(json!([]))
    })
    .middleware(async |ctx: Context| -> Result<()> {
        ctx.response.status(401).send("Send a token.")?;

        ctx.next().await;

        Ok(())
    });

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(401);
    assert!(seen().is_empty());
}

#[tokio::test]
async fn a_middleware_of_the_server_sees_the_404_after_next() {
    Route::get("/orders", trail);
    Server::middleware(around("server"));

    TestRequest::new()
        .get("/missing")
        .await
        .assert_status_code(404);
    assert_eq!(
        seen()[1],
        r#"server after 404 {"status":404,"code":"E_NOT_FOUND_ERROR","name":"NotFoundException","message":"Route GET:/missing not found"}"#
    );
}

/// A struct of the container that runs around the method.
#[middleware(name = "timing")]
pub struct Timing;

impl Middleware for Timing {
    async fn handle(&self, ctx: Context) -> Result<()> {
        ctx.response.header("X-Before", "yes");

        ctx.next().await;

        // The answer is given, and its headers are still open.
        ctx.response.header("Server-Timing", "app;dur=1");
        ctx.response.status(500);
        push(format!("timing saw {}", ctx.response.status_code()));

        Ok(())
    }
}

#[tokio::test]
async fn a_struct_runs_around_the_method_and_writes_a_header_after_it() {
    Route::get("/orders", async |ctx: Context| {
        ctx.response.status(202).send(json!([]))
    })
    .middleware("timing");

    let response = TestRequest::new().get("/orders").await;

    response
        .assert_status_code(202)
        .assert_header_contains(json!({ "x-before": "yes", "server-timing": "app;dur=1" }));
    assert_eq!(seen(), ["timing saw 202"]);
}

#[tokio::test]
async fn a_header_of_a_terminator_comes_too_late() {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])))
        .interceptor(async |ctx: Context| -> Result<Value> {
            ctx.response.header("X-Intercepted", "yes");

            Ok(ctx.response.body())
        })
        .terminator(async |ctx: Context| -> Result<()> {
            ctx.response.header("X-Late", "yes");
            push(format!("late {}", ctx.response.has_header("x-late")));

            Ok(())
        });

    TestRequest::new()
        .get("/orders")
        .await
        .assert_header_contains(json!({ "x-intercepted": "yes" }))
        .assert_header_not_contains_key("x-late");
    assert_eq!(seen(), ["late false"]);
}

/// Answers an error with the account of the scope.
struct ScopedHandler;

impl athenna_http::ExceptionHandler for ScopedHandler {
    async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
        let account = ACCOUNT.try_with(Clone::clone).unwrap_or_default();

        ctx.response
            .status(ctx.error.status)
            .send(json!({ "account": account }))
    }
}

#[tokio::test]
async fn a_scope_opened_around_next_covers_the_handler_of_errors() {
    HttpKernel::register_exception_handler(ScopedHandler);
    Route::get("/orders", async |_: Context| -> Result<Response> {
        Err(NotFoundException::new("The order was not found."))
    })
    .middleware(async |ctx: Context| -> Result<()> {
        ACCOUNT.scope("acme".to_string(), ctx.next()).await;

        Ok(())
    });

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(404)
        .assert_body_deep_equal(json!({ "account": "acme" }));
}

/// A protection of the project that takes the place of the one of Athenna.
#[middleware(name = "csrf")]
pub struct OwnCsrf;

impl Middleware for OwnCsrf {
    async fn handle(&self, ctx: Context) -> Result<()> {
        ctx.response.header("X-Own-Csrf", "yes");

        Ok(())
    }
}

#[tokio::test]
async fn a_middleware_of_the_project_takes_the_place_of_one_of_athenna() {
    Route::post("/profile", async |ctx: Context| ctx.response.send(())).middleware("csrf");

    // The one of Athenna would need a session before it.
    TestRequest::new()
        .post("/profile")
        .header("Sec-Fetch-Site", "cross-site")
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({ "x-own-csrf": "yes" }));
}
