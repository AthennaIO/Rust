//! Two routes, the same ones of `benchmarks/apps`.

use athenna::prelude::*;

/// The path of the routes.
#[derive(Debug, Validate)]
pub struct OrderParams {
    /// The order.
    pub id: u64,
}

/// The body of a new item.
#[derive(Debug, Validate)]
pub struct NewItem {
    /// Its name.
    #[validate(min_length(2))]
    pub name: String,
    /// Who receives it.
    #[validate(email)]
    pub email: String,
    /// How many.
    #[validate(min(1))]
    pub quantity: u32,
}

/// What the route of a new item expects.
#[derive(RouteSchema)]
pub struct AddItem {
    params: OrderParams,
    body: NewItem,
}

/// The defaults of a new project, but the limit of requests, which would refuse the test, and
/// the log of each request, which the other applications do not write.
#[config]
pub fn http() -> HttpConfig {
    let mut http = HttpConfig::default();

    http.rate_limit.enabled = false;

    http
}

/// The routes.
#[routes]
pub fn routes() {
    Route::get("/orders/:id", async |ctx: Context| {
        let id: u64 = ctx.request.param("id")?;

        ctx.response
            .send(json!({ "id": id, "status": "paid", "total": 4990 }))
    });

    Route::post("/orders/:id/items", async |ctx: Context<AddItem>| {
        let id = ctx.request.params().id;
        let item = ctx.request.body();

        ctx.response.status(201).send(json!({
            "order": id,
            "name": item.name,
            "email": item.email,
            "quantity": item.quantity
        }))
    });
}
