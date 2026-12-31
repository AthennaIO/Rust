//! The test that an agent runs after a change.

use ::bench as _;
use athenna::prelude::*;

#[athenna::test(http)]
async fn adds_an_item() {
    TestRequest::new()
        .post("/orders/7/items")
        .body(json!({ "name": "Notebook", "email": "ana@example.com", "quantity": 2 }))
        .await
        .assert_status_code(201);
}

#[athenna::test(http)]
async fn refuses_an_item_that_is_wrong() {
    TestRequest::new()
        .post("/orders/7/items")
        .body(json!({ "name": "N", "email": "no", "quantity": 0 }))
        .await
        .assert_status_code(422);
}
