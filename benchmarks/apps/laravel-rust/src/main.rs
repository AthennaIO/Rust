//! The two routes in Laravel for Rust, with its own validation and the allocator of its new
//! projects.

use std::process::ExitCode;

use laravel::http::Created;
use laravel::prelude::*;
use serde_json::{Value, json};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[laravel::input]
#[validate(anyone)]
struct NewItem {
    #[validate(required, min_length(2))]
    name: String,
    #[validate(required, email)]
    email: String,
    #[validate(min_value(1))]
    quantity: u32,
}

async fn show(Params(id): Params<u64>) -> Json<Value> {
    Json(json!({ "id": id, "status": "paid", "total": 4990 }))
}

async fn add_item(Params(id): Params<u64>, Valid(item): Valid<NewItem>) -> Created<Value> {
    Created(json!({
        "order": id, "name": item.name, "email": item.email, "quantity": item.quantity
    }))
}

fn routes(route: &mut Router) {
    route.get("/orders/{id}", show);
    route.post("/orders/{id}/items", add_item);
}

fn main() -> ExitCode {
    Application::configure()
        .with_routing(|routing, _| {
            routing.api(routes).api_prefix("");
        })
        .run()
}
