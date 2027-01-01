---
name: athenna-testing
description: Use when you write or change a test, or when you have to prove that a change works. Says what is worth a test, which kind, and what makes a test prove nothing.
---

# What to test, and how

| You changed | Write |
| --- | --- |
| A route | A test that calls it, with the status and the body |
| A rule of the business | A test of the service, with the example of `docs/business/` |
| A bug | The test that fails before the fix |
| A query or a list | A test with data of two owners, and the number of queries |
| A call to another service | A test with a fake answer, and one with the service down |
| A name or a folder | Nothing new: the tests that exist must pass |

For a route, test what works, what is invalid, and who may not do it. Do not write a test for each line.

```rust standalone_crate
use athenna::prelude::*;

#[derive(Debug, Validate)]
pub struct NewOrder {
    #[validate(min_length(2))]
    pub item: String,
}

#[derive(RouteSchema)]
pub struct StoreOrder {
    body: NewOrder,
}

#[routes]
pub fn http() {
    Route::post("/orders", async |ctx: Context<StoreOrder>| {
        ctx.response.status(201).send(json!({ "item": ctx.request.body().item }))
    });
}

#[athenna::test(http)]
async fn an_order_needs_the_name_of_the_item() {
    let request = TestRequest::new();

    request
        .post("/orders")
        .body(json!({ "item": "book" }))
        .await
        .assert_status_code(201);
    request.post("/orders").body(json!({ "item": "b" })).await.assert_status_code(422);
}
```

## A test that proves nothing

- It still passes when you undo the change. Try it.
- It only checks that a mock was called, and the mock is the thing under test.
- It repeats the code: the expected value comes from the same function.
- It checks "no error" and not the result.

## Rules

- **Do not change a test to make it pass.** First find out which one is right, the test or the code.
- **Nothing leaves the computer.** Fake each call to another service.
- **Use the real database.** Each test runs in a transaction that never commits, so they do not see each other.
- **Do not wait with a fixed time.** Wait for the condition.

## Read more

- `athenna guide http/http-tests`
- `athenna guide test/testing#the-database`
- `athenna guide database/database#counting-queries`
- `athenna guide common/http-client#faking-responses`
- `athenna guide ioc/container#replacing-a-method`
- `athenna guide common/concurrency#waiting-for-a-condition`
- `athenna guide artisan/console-tests`
