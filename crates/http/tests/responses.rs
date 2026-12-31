//! What a method answers.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_http::prelude::*;

#[tokio::test]
async fn send_answers_json_a_text_or_nothing() {
    Route::get("/json", async |ctx: Context| {
        ctx.response.status(201).send(json!({ "id": 7 }))
    });
    Route::get("/text", async |ctx: Context| ctx.response.send("ok"));
    Route::get("/empty", async |ctx: Context| {
        ctx.response.status(204).send(())
    });
    Route::get("/html", async |ctx: Context| {
        ctx.response.html("<h1>Ana</h1>")
    });
    Route::get("/bytes", async |ctx: Context| {
        ctx.response.send_bytes(vec![1, 2, 3], "application/pdf")
    });
    Route::get("/typed", async |ctx: Context| {
        ctx.response
            .header("Content-Type", "application/vnd.api+json")
            .send(json!([]))
    });

    let request = TestRequest::new();
    let json = request.get("/json").await;

    json.assert_status_code(201)
        .assert_header_contains(json!({ "content-type": "application/json; charset=utf-8" }))
        .assert_body_deep_equal(json!({ "id": 7 }));
    request
        .get("/text")
        .await
        .assert_header_contains(json!({ "content-type": "text/plain; charset=utf-8" }));
    assert_eq!(request.get("/empty").await.text(), "");
    request
        .get("/html")
        .await
        .assert_header_contains(json!({ "content-type": "text/html; charset=utf-8" }));
    assert_eq!(request.get("/bytes").await.bytes(), [1, 2, 3]);
    request
        .get("/typed")
        .await
        .assert_header_contains(json!({ "content-type": "application/vnd.api+json" }));
}

#[tokio::test]
async fn the_first_answer_stays() {
    Route::get("/twice", async |ctx: Context| {
        ctx.response.status(201).send("first")?;
        ctx.response.status(500).header("X-Late", 1).send("second")
    });
    Route::get("/unsent", async |ctx: Context| -> Result<Response> {
        ctx.response.status(202);

        Ok(ctx.response)
    });

    let request = TestRequest::new();
    let twice = request.get("/twice").await;

    // The status and the body stay, and a header still goes until the answer leaves.
    twice
        .assert_status_code(201)
        .assert_header_contains(json!({ "x-late": "1" }));
    assert_eq!(twice.text(), "first");

    let unsent = request.get("/unsent").await;

    unsent.assert_status_code(202);
    assert_eq!(unsent.text(), "");
}

#[tokio::test]
async fn headers_are_written_and_a_bad_one_fails_the_request() {
    Route::get("/headers", async |ctx: Context| {
        ctx.response
            .header("X-One", 1)
            .header("Set-Cookie", "a=1")
            .header("Set-Cookie", "b=2")
            .safe_header("X-One", 2)
            .header("X-Gone", "yes")
            .remove_header("x-gone");

        assert!(ctx.response.has_header("x-one"));
        assert_eq!(ctx.response.headers()["x-one"], "1");

        ctx.response.send(json!({}))
    });
    Route::get("/injection", async |ctx: Context| {
        ctx.response
            .header("X-Name", "Ana\r\nSet-Cookie: admin=1")
            .send(json!({}))
    });

    let request = TestRequest::new();

    request.get("/headers").await.assert_header_contains(json!({
        "x-one": "1",
        "set-cookie": ["a=1", "b=2"],
    }));
    request
        .get("/injection")
        .await
        .assert_status_code(500)
        .assert_header_not_contains_key("set-cookie")
        .assert_header_not_contains_key("x-name");
}

#[tokio::test]
async fn redirect_to_uses_302_or_the_status_of_a_redirect() {
    Route::get("/found", async |ctx: Context| {
        ctx.response.redirect_to("/new")
    });
    Route::get("/moved", async |ctx: Context| {
        ctx.response.status(301).redirect_to("/new")
    });
    Route::redirect("/docs", "https://example.com/docs", 308);

    let request = TestRequest::new();

    request
        .get("/found")
        .await
        .assert_status_code(302)
        .assert_header_contains(json!({ "location": "/new" }));
    request.get("/moved").await.assert_status_code(301);
    request
        .get("/docs")
        .await
        .assert_status_code(308)
        .assert_header_contains(json!({ "location": "https://example.com/docs" }));
}

#[tokio::test]
async fn a_file_is_sent_from_its_folder_and_never_from_outside() {
    let folder = std::env::temp_dir().join(format!("athenna-http-files-{}", std::process::id()));

    std::fs::create_dir_all(folder.join("reports")).unwrap();
    std::fs::write(folder.join("reports/monthly.csv"), "name,total\nAna,42\n").unwrap();
    std::fs::write(folder.join("secret.txt"), "secret").unwrap();

    let root = folder.join("reports");
    let other = root.clone();

    Route::get("/files/*", move |ctx: Context| {
        let root = root.clone();

        async move {
            let path: String = ctx.request.param("*")?;

            ctx.response.send_file(path).root(root).await
        }
    });
    Route::get("/download", move |ctx: Context| {
        let other = other.clone();

        async move {
            ctx.response
                .download("monthly.csv", "relatório.csv")
                .root(other)
                .await
        }
    });

    let request = TestRequest::new();
    let file = request.get("/files/monthly.csv").await;

    file.assert_status_code(200).assert_header_contains(json!({
        "content-type": "text/csv; charset=utf-8",
        "content-length": "18",
    }));
    assert_eq!(file.text(), "name,total\nAna,42\n");
    request
        .get("/files/..%2Fsecret.txt")
        .await
        .assert_status_code(404);
    request
        .get("/files/missing.csv")
        .await
        .assert_status_code(404);
    request.get("/download").await.assert_header_contains(json!({
        "content-disposition": "attachment; filename=\"relat_rio.csv\"; filename*=UTF-8''relat%C3%B3rio.csv",
    }));

    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn sent_tells_whether_the_answer_was_given() {
    Route::get("/orders", async |ctx: Context| ctx.response.send("ok")).middleware(
        async |ctx: Context| {
            let before = ctx.response.sent();

            ctx.next().await;
            ctx.response
                .header("X-Sent", format!("{before} {}", ctx.response.sent()));

            Ok(())
        },
    );

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({ "x-sent": "false true" }));
}
