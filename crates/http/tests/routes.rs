//! The functions of `Route` that create a route for each method.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_http::prelude::*;

fn methods(path: &str) -> Vec<String> {
    Route::list()
        .into_iter()
        .find(|route| route.url == path)
        .map(|route| route.methods)
        .unwrap_or_default()
}

#[tokio::test]
async fn each_function_answers_its_methods() {
    Route::get("/get", async |ctx: Context| ctx.response.send("get"));
    Route::head("/head", async |ctx: Context| ctx.response.send("head"));
    Route::post("/post", async |ctx: Context| ctx.response.send("post"));
    Route::put("/put", async |ctx: Context| ctx.response.send("put"));
    Route::patch("/patch", async |ctx: Context| ctx.response.send("patch"));
    Route::delete("/delete", async |ctx: Context| ctx.response.send("delete"));
    Route::options("/options", async |ctx: Context| {
        ctx.response.send("options")
    });
    Route::any("/any", async |ctx: Context| {
        let method = ctx.request.method().to_string();

        ctx.response.send(method)
    });

    assert_eq!(methods("/get"), ["GET", "HEAD"]);
    assert_eq!(methods("/head"), ["HEAD"]);
    assert_eq!(methods("/post"), ["POST"]);
    assert_eq!(methods("/put"), ["PUT"]);
    assert_eq!(methods("/patch"), ["PATCH"]);
    assert_eq!(methods("/delete"), ["DELETE"]);
    assert_eq!(methods("/options"), ["OPTIONS"]);
    assert_eq!(
        methods("/any"),
        ["HEAD", "OPTIONS", "GET", "POST", "PUT", "PATCH", "DELETE"]
    );

    let request = TestRequest::new();

    assert_eq!(request.get("/get").await.text(), "get");
    request.head("/head").await.assert_status_code(200);
    assert_eq!(request.post("/post").await.text(), "post");
    assert_eq!(request.put("/put").await.text(), "put");
    assert_eq!(request.patch("/patch").await.text(), "patch");
    assert_eq!(request.delete("/delete").await.text(), "delete");
    assert_eq!(request.options("/options").await.text(), "options");
    assert_eq!(request.patch("/any").await.text(), "PATCH");
    request.post("/get").await.assert_status_code(404);
}

#[cfg(feature = "view")]
#[tokio::test]
async fn a_route_may_render_a_view() {
    athenna_view::View::create_template("welcome", "Hello, {{ name }}!");
    Route::view("/welcome", "welcome", json!({ "name": "Ana" }));

    let response = TestRequest::new().get("/welcome").await;

    response.assert_status_code(200);
    assert_eq!(response.text(), "Hello, Ana!");
}
