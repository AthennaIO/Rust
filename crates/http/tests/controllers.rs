//! Methods of controllers and closures as the answers of routes, and resources.
#![allow(clippy::unwrap_used, clippy::missing_errors_doc)]

use athenna_common::prelude::*;
use athenna_http::prelude::*;
use athenna_ioc::prelude::*;

#[service]
struct Prices {
    #[value("app.fee", default = 5)]
    fee: u32,
}

/// The orders.
#[controller]
pub struct OrderController {
    prices: Inject<Prices>,
}

#[controller]
impl OrderController {
    /// The list.
    pub async fn index(&self, ctx: Context) -> Result<Response> {
        ctx.response.send(json!([{ "id": 1 }]))
    }

    /// One order, with the fee of a service.
    pub async fn show(&self, ctx: Context) -> Result<Response> {
        let id: u64 = ctx.request.param("id")?;

        ctx.response
            .send(json!({ "id": id, "fee": self.prices.fee }))
    }

    /// Create one.
    pub async fn store(&self, ctx: Context) -> Result<Response> {
        ctx.response.status(201).send(ctx.request.body())
    }

    /// Always fails.
    pub async fn closed(&self, _: Context) -> Result<Response> {
        Err(ForbiddenException::new("The order is closed.").help("Open it first."))
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the stock is empty")]
struct StockError;

async fn own_error(_: Context) -> std::result::Result<Response, StockError> {
    Err(StockError)
}

#[tokio::test]
async fn a_method_of_a_controller_and_a_closure_answer_routes() {
    Route::get("/orders/:id", OrderController::show);
    Route::post("/orders/:id/close", OrderController::closed);
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
    Route::get("/stock", own_error);

    let request = TestRequest::new();

    request
        .get("/orders/7")
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "id": 7, "fee": 5 }));
    request.get("/health").await.assert_status_code(200);
    assert_eq!(request.get("/health").await.text(), "ok");
    request
        .post("/orders/7/close")
        .await
        .assert_status_code(403)
        .assert_body_contains(json!({
            "status": 403,
            "code": "E_FORBIDDEN_ERROR",
            "name": "ForbiddenException",
            "message": "The order is closed.",
            "help": "Open it first.",
        }));
    request.get("/stock").await.assert_status_code(500);
}

#[tokio::test]
async fn a_resource_has_the_methods_that_exist() {
    Route::resource::<OrderController>("orders");
    Route::resource::<OrderController>("users.orders").only([RouteResourceType::Show]);

    let routes: Vec<(String, Vec<String>, Option<String>)> = Route::list()
        .into_iter()
        .map(|route| (route.url, route.methods, route.name))
        .collect();

    assert_eq!(
        routes,
        [
            (
                "/orders".into(),
                vec!["GET".into(), "HEAD".into()],
                Some("OrderController.index".into())
            ),
            (
                "/orders".into(),
                vec!["POST".into()],
                Some("OrderController.store".into())
            ),
            (
                "/orders/:id".into(),
                vec!["GET".into(), "HEAD".into()],
                Some("OrderController.show".into())
            ),
            (
                "/users/:user_id/orders/:id".into(),
                vec!["GET".into(), "HEAD".into()],
                Some("OrderController.show".into())
            ),
        ]
    );

    let request = TestRequest::new();

    request
        .get("/orders")
        .await
        .assert_body_deep_equal(json!([{ "id": 1 }]));
    request
        .post("/orders")
        .body(json!({ "item": "book" }))
        .await
        .assert_status_code(201)
        .assert_body_deep_equal(json!({ "item": "book" }));
    request
        .get("/users/1/orders/2")
        .await
        .assert_body_contains(json!({ "id": 2 }));
    request.put("/orders/2").await.assert_status_code(404);
}

/// How many times the terminators of the resource ran.
static COUNTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A middleware, given as a value and by its name.
#[middleware(name = "area")]
pub struct Area;

impl Middleware for Area {
    async fn handle(&self, ctx: Context) -> Result<()> {
        ctx.response.header("X-Area", "sales");

        Ok(())
    }
}

/// An interceptor, given as a value and by its name.
#[interceptor(name = "wrapped")]
pub struct Wrapped;

impl Interceptor for Wrapped {
    async fn intercept(&self, ctx: Context) -> Result<Value> {
        Ok(json!({ "wrapped": ctx.response.body() }))
    }
}

/// A terminator, given as a value and by its name.
#[terminator(name = "counted")]
pub struct Counted;

impl Terminator for Counted {
    async fn terminate(&self, _: Context) -> Result<()> {
        COUNTED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);

        Ok(())
    }
}

#[tokio::test]
async fn a_resource_takes_middlewares_interceptors_and_terminators() {
    Route::resource::<OrderController>("orders")
        .only([RouteResourceType::Index])
        .middleware(Area)
        .middleware("area")
        .middleware(async |ctx: Context| {
            ctx.response.header("X-Resource", "orders");

            Ok(())
        })
        .interceptor(Wrapped)
        .interceptor(async |ctx: Context| Ok(json!({ "data": ctx.response.body() })))
        .interceptor("wrapped")
        .terminator(Counted)
        .terminator("counted")
        .terminator(async |ctx: Context| {
            assert_eq!(ctx.response.status_code(), 200);
            COUNTED.fetch_add(10, std::sync::atomic::Ordering::SeqCst);

            Ok(())
        });

    TestRequest::new()
        .get("/orders")
        .await
        .assert_header_contains(json!({ "x-area": "sales", "x-resource": "orders" }))
        .assert_body_deep_equal(json!({ "wrapped": { "data": { "wrapped": [{ "id": 1 }] } } }));
    assert_eq!(COUNTED.load(std::sync::atomic::Ordering::SeqCst), 12);
}

#[tokio::test]
async fn a_resource_may_leave_out_some_methods_and_live_in_a_group() {
    Route::group(|| {
        Route::resource::<OrderController>("orders").except([RouteResourceType::Store]);
    })
    .prefix("/v1");

    let routes: Vec<(String, Vec<String>)> = Route::list()
        .into_iter()
        .map(|route| (route.url, route.methods))
        .collect();

    assert_eq!(
        routes,
        [
            ("/v1/orders".into(), vec!["GET".into(), "HEAD".into()]),
            ("/v1/orders/:id".into(), vec!["GET".into(), "HEAD".into()]),
        ]
    );

    let request = TestRequest::new();

    request
        .get("/v1/orders/3")
        .await
        .assert_body_contains(json!({ "id": 3 }));
    request.post("/v1/orders").await.assert_status_code(404);
}
