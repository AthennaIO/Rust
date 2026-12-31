```rust
#[athenna::test]
async fn lists_the_orders() {
    Route::get("/orders", async |ctx: Context| {
        ctx.response.send(json!([{ "id": 1, "item": "book" }]))
    });

    let response = TestRequest::new().get("/orders").await;

    response
        .assert_status_code(200)
        .assert_body_contains(json!([{ "item": "book" }]));
}
```
