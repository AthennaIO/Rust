//! Swagger UI and the document at `http.swagger.route_prefix`.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;

#[tokio::test]
async fn answers_the_page_the_document_and_the_files() {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).summary("List orders");

    let request = TestRequest::new();
    let page = request.get("/docs").await;

    page.assert_status_code(200)
        .assert_header_contains(json!({ "content-type": "text/html; charset=utf-8" }))
        .assert_header_contains_key("content-security-policy");
    assert!(
        page.text()
            .contains(r#"<div id="swagger-ui" data-url="/docs/json""#)
    );
    assert!(
        page.text()
            .contains(r#"<script src="/docs/static/swagger-ui-bundle.js""#)
    );
    assert!(
        !page.text().contains("<script>"),
        "no script inside the page"
    );

    let json = request.get("/docs/json").await;

    json.assert_status_code(200)
        .assert_header_contains(json!({ "content-type": "application/json; charset=utf-8" }));
    assert_eq!(
        json.json()["paths"]["/orders"]["get"]["summary"],
        "List orders"
    );
    assert_eq!(
        json.json()["paths"].get("/docs"),
        None,
        "the docs are not documented"
    );

    let yaml = request.get("/docs/yaml").await;

    yaml.assert_status_code(200)
        .assert_header_contains(json!({ "content-type": "application/x-yaml" }));
    assert!(yaml.text().contains("List orders"));

    let bundle = request.get("/docs/static/swagger-ui-bundle.js").await;

    bundle
        .assert_status_code(200)
        .assert_header_contains(json!({ "content-type": "text/javascript; charset=utf-8" }));
    assert_eq!(bundle.bytes().len(), 1_526_890);
    request
        .get("/docs/static/swagger-ui.css")
        .await
        .assert_header_contains(json!({ "content-type": "text/css; charset=utf-8" }));
    request
        .get("/docs/static/secret.txt")
        .await
        .assert_status_code(404);
    request
        .get("/docs/static/../Cargo.toml")
        .await
        .assert_status_code(404);
    assert_eq!(
        Route::list().len(),
        1,
        "the docs are not routes of the project"
    );
}

#[tokio::test]
async fn follows_the_configuration() {
    let request = TestRequest::new();

    Config::set("http.swagger.route_prefix", "/api/docs/").unwrap();
    request.get("/api/docs").await.assert_status_code(200);
    request.get("/api/docs/json").await.assert_status_code(200);
    request.get("/docs").await.assert_status_code(404);
    assert!(
        request
            .get("/api/docs")
            .await
            .text()
            .contains(r#"href="/api/docs/static/swagger-ui.css""#)
    );

    // Without its own policy, the docs have the one of `http.helmet`.
    Config::set("http.swagger.static_csp", false).unwrap();
    assert_eq!(
        request
            .get("/api/docs")
            .await
            .header("content-security-policy"),
        Csp::new().value().as_deref()
    );

    Config::set("http.helmet.content_security_policy", None::<Csp>).unwrap();
    request
        .get("/api/docs")
        .await
        .assert_header_not_contains_key("content-security-policy");

    Config::set("http.swagger.enabled", false).unwrap();
    request.get("/api/docs").await.assert_status_code(404);
    request.get("/api/docs/json").await.assert_status_code(404);
}

#[tokio::test]
async fn a_route_of_the_project_wins() {
    Route::redirect("/docs", "https://example.com/docs", 301);
    Route::get("/*", async |ctx: Context| {
        ctx.response.send("everything else")
    });

    let request = TestRequest::new();

    request.get("/docs").await.assert_status_code(301);
    request.get("/docs/json").await.assert_status_code(200);
    assert_eq!(request.get("/elsewhere").await.text(), "everything else");
    assert_eq!(request.get("/docs/other").await.text(), "everything else");
}

#[tokio::test]
async fn the_global_middlewares_run_for_the_docs() {
    Server::middleware(async |ctx: Context| {
        ctx.response.header("X-Seen", "yes");

        Ok(())
    });

    TestRequest::new()
        .get("/docs/json")
        .await
        .assert_header_contains(json!({ "x-seen": "yes" }));
}
