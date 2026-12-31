//! What a method reads of a request.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;

#[tokio::test]
async fn the_parts_of_a_request_are_read() {
    Config::set("app.url", "https://example.com").unwrap();
    Route::get("/orders/:id", async |ctx: Context| {
        let request = &ctx.request;

        ctx.response.send(json!({
            "id": request.param::<u64>("id")?,
            "page": request.query::<u32>("page")?,
            "tags": request.queries()["tag"],
            "missing": request.query::<String>("missing")?,
            "agent": request.header("User-Agent"),
            "method": request.method(),
            "baseUrl": request.base_url(),
            "originalUrl": request.original_url(),
            "routeUrl": request.route_url(),
            "routeName": request.route_name(),
            "hostname": request.hostname(),
            "port": request.port(),
            "protocol": request.protocol(),
            "version": request.version(),
            "ip": request.ip(),
            "baseHostUrl": request.base_host_url(),
        }))
    })
    .name("orders.show");

    let response = TestRequest::new()
        .get("/orders/7?page=2&tag=a&tag=b")
        .header("User-Agent", "tests")
        .header("Host", "example.com:8080")
        .await;

    response
        .assert_status_code(200)
        .assert_body_deep_equal(json!({
            "id": 7,
            "page": 2,
            "tags": ["a", "b"],
            "missing": null,
            "agent": "tests",
            "method": "GET",
            "baseUrl": "/orders/7",
            "originalUrl": "/orders/7?page=2&tag=a&tag=b",
            "routeUrl": "/orders/:id",
            "routeName": "orders.show",
            "hostname": "example.com",
            "port": 8080,
            "protocol": "http",
            "version": "1.1",
            "ip": "127.0.0.1",
            "baseHostUrl": "http://example.com:8080/orders/7",
        }));
}

#[tokio::test]
async fn a_parameter_that_does_not_convert_is_not_found_and_a_query_is_unprocessable() {
    Route::get("/orders/:id", async |ctx: Context| {
        let id: u64 = ctx.request.param("id")?;

        ctx.response.send(json!({ "id": id }))
    });
    Route::get("/list", async |ctx: Context| {
        let page: u32 = ctx.request.query("page")?.unwrap_or(1);

        ctx.response.send(json!({ "page": page }))
    });
    Route::get("/wrong", async |ctx: Context| {
        let id: u64 = ctx.request.param("id")?;

        ctx.response.send(json!({ "id": id }))
    });

    let request = TestRequest::new();

    request
        .get("/orders/abc")
        .await
        .assert_status_code(404)
        .assert_body_contains(json!({ "message": "Route GET:/orders/abc not found" }));
    request.get("/list?page=abc").await.assert_status_code(422);
    request
        .get("/list")
        .await
        .assert_body_deep_equal(json!({ "page": 1 }));
    request.get("/wrong").await.assert_status_code(500);
}

#[tokio::test]
async fn the_body_is_json_a_form_or_a_text() {
    Route::post("/echo", async |ctx: Context| {
        ctx.response.send(json!({
            "body": ctx.request.body(),
            "city": ctx.request.input::<String>("address.city")?,
            "only": ctx.request.only(["name"]),
            "except": ctx.request.except(["name"]),
            "raw": ctx.request.raw_body().len(),
        }))
    });

    let request = TestRequest::new();

    request
        .post("/echo")
        .body(json!({ "name": "Ana", "address": { "city": "Lima" } }))
        .await
        .assert_status_code(200)
        .assert_body_contains(json!({
            "city": "Lima",
            "only": { "name": "Ana" },
            "except": { "address": { "city": "Lima" } },
        }));
    request
        .post("/echo")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .payload("name=Ana+Lima&tag=a&tag=b")
        .await
        .assert_body_contains(json!({ "body": { "name": "Ana Lima", "tag": ["a", "b"] } }));
    request
        .post("/echo")
        .header("Content-Type", "text/plain")
        .payload("hello")
        .await
        .assert_body_contains(json!({ "body": "hello", "raw": 5 }));
    request
        .post("/echo")
        .header("Content-Type", "application/json")
        .await
        .assert_body_contains(json!({ "body": {} }));
    request
        .post("/echo")
        .header("Content-Type", "application/json")
        .payload("{")
        .await
        .assert_status_code(400)
        .assert_body_contains(json!({ "code": "E_BAD_REQUEST_ERROR" }));
    request
        .post("/echo")
        .header("Content-Type", "application/pdf")
        .payload("%PDF")
        .await
        .assert_status_code(415)
        .assert_body_contains(json!({ "code": "E_UNSUPPORTED_MEDIA_TYPE" }));
}

#[tokio::test]
async fn a_body_bigger_than_the_limit_is_refused_before_the_method() {
    Config::set("http.body_limit", 8).unwrap();
    Route::post("/echo", async |ctx: Context| {
        ctx.response.send(ctx.request.body())
    });

    TestRequest::new()
        .post("/echo")
        .body(json!({ "name": "Ana Lima" }))
        .await
        .assert_status_code(413)
        .assert_body_contains(json!({ "code": "E_PAYLOAD_TOO_LARGE_ERROR" }));
}

#[tokio::test]
async fn a_route_that_does_not_exist_answers_404_and_a_bad_url_400() {
    Route::get("/files/:name", async |ctx: Context| {
        ctx.response.send(ctx.request.params())
    });

    let request = TestRequest::new();

    request
        .post("/files/a?x=1")
        .await
        .assert_status_code(404)
        .assert_body_contains(json!({
            "code": "E_NOT_FOUND_ERROR",
            "message": "Route POST:/files/a?x=1 not found",
        }));
    request
        .get("/files/a%20b")
        .await
        .assert_body_deep_equal(json!({ "name": "a b" }));
    request.get("/files/%zz").await.assert_status_code(400);
    request
        .get(&format!("/files/{}", "x".repeat(101)))
        .await
        .assert_status_code(414);
    request
        .get(&format!("/files/{}", "x".repeat(100)))
        .await
        .assert_status_code(200);
}

#[tokio::test]
async fn get_answers_head_without_a_body() {
    Route::get("/orders", async |ctx: Context| {
        ctx.response.header("X-Total", 2).send(json!([1, 2]))
    });

    let response = TestRequest::new().head("/orders").await;

    response
        .assert_status_code(200)
        .assert_header_contains(json!({ "x-total": "2", "content-length": "5" }));
    assert_eq!(response.text(), "");
}

#[tokio::test]
async fn the_filters_of_a_list_come_from_the_query() {
    Route::get("/users", async |ctx: Context| {
        let filters = ctx
            .request
            .filters()
            .select(["id", "name"])
            .wheres(["status", "age"])
            .max_limit(50)
            .await?;

        ctx.response.send(&filters)
    });

    let request = TestRequest::new();

    request
        .get("/users")
        .query("page", "2")
        .query("limit", "500")
        .query("select", "id,name")
        .query("where", "status:=:active,age:>=:18")
        .query("orderby", "-createdAt")
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({
            "page": 2,
            "limit": 50,
            "search": "",
            "select": ["id", "name"],
            "includes": [],
            "where": [
                { "field": "status", "op": "=", "value": "active" },
                { "field": "age", "op": ">=", "value": 18 },
            ],
            "orderBy": [{ "field": "createdAt", "direction": "DESC" }],
        }));
    request
        .get("/users")
        .query("where", "password:=:x")
        .await
        .assert_status_code(422)
        .assert_body_contains(json!({ "code": "E_INVALID_FILTER" }));
}
