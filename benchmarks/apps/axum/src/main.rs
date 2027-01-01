//! The two routes in Axum, with the crate `validator`.

use axum::extract::Path;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::signal::unix::{SignalKind, signal};
use validator::Validate;

#[derive(Deserialize, Validate)]
struct NewItem {
    #[validate(length(min = 2))]
    name: String,
    #[validate(email)]
    email: String,
    #[validate(range(min = 1))]
    quantity: u32,
}

async fn show(Path(id): Path<u64>) -> Json<Value> {
    Json(json!({ "id": id, "status": "paid", "total": 4990 }))
}

async fn add_item(Path(id): Path<u64>, Json(item): Json<NewItem>) -> Response {
    if let Err(errors) = item.validate() {
        return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!(errors))).into_response();
    }

    let item = json!({
        "order": id, "name": item.name, "email": item.email, "quantity": item.quantity
    });

    (StatusCode::CREATED, Json(item)).into_response()
}

#[tokio::main]
async fn main() {
    let app = Router::new()
        .route("/orders/{id}", get(show))
        .route("/orders/{id}/items", post(add_item));
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await.unwrap();

    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            signal(SignalKind::terminate()).unwrap().recv().await;
        })
        .await
        .unwrap();
}
