//! The log of each request, after its answer.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_logger::prelude::*;

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Keeps each line in memory.
struct Memory {
    channel: Channel,
}

impl Driver for Memory {
    fn transport(&self, message: &Message) {
        LINES
            .lock()
            .unwrap()
            .push(self.channel.format(message, true));
    }
}

/// Write the channel `request` in memory, as JSON.
fn capture() {
    let _ = DriverFactory::create_driver("memory", |channel| Memory { channel });

    Config::set(
        "logging.channels.request",
        Channel::new("memory").level(Level::Trace).formatter("json"),
    )
    .unwrap();
}

fn lines() -> Vec<Value> {
    std::mem::take(&mut *LINES.lock().unwrap())
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[tokio::test]
async fn each_request_is_written_with_its_answer_and_its_secrets_hidden() {
    capture();
    Route::post("/orders/:id", async |ctx: Context| {
        ctx.data.set("account", "lima");

        ctx.response
            .status(201)
            .header("Set-Cookie", "session=s3cr3t")
            .send(json!({ "id": 7 }))
    })
    .middleware(async |_: Context| Ok(()));

    TestRequest::new()
        .authorize("Bearer t0k3n")
        .post("/orders/7")
        .header("Cookie", "session=s3cr3t")
        .query("page", "2")
        .query("signature", "s1gn")
        .body(json!({ "name": "Ana", "password": "p4ss" }))
        .await
        .assert_status_code(201);

    let lines = lines();

    assert_eq!(lines.len(), 1, "{lines:?}");

    let line = &lines[0];

    assert_eq!(line["method"], "POST");
    assert_eq!(line["path"], "/orders/7");
    assert_eq!(
        line["url"],
        "http://localhost/orders/7?page=2&signature=***"
    );
    assert_eq!(line["status"], 201);
    assert!(line["duration"].as_f64().unwrap() >= 0.0);
    assert_eq!(line["params"], json!({ "id": "7" }));
    assert_eq!(line["queries"], json!({ "page": "2", "signature": "***" }));
    assert_eq!(line["body"], json!({ "name": "Ana", "password": "***" }));
    assert_eq!(line["headers"]["authorization"], "***");
    assert_eq!(line["headers"]["cookie"], "***");
    assert_eq!(line["response_headers"]["set-cookie"], "***");
    assert_eq!(line["response_body"], json!({ "id": 7 }));
    assert_eq!(line["data"], json!({ "account": "lima" }));

    let text = serde_json::to_string(line).unwrap();

    assert!(
        !["t0k3n", "s3cr3t", "p4ss", "s1gn"]
            .iter()
            .any(|secret| text.contains(secret))
    );
}

#[tokio::test]
async fn a_request_without_a_route_and_a_failed_one_are_written_too() {
    capture();
    Route::get("/fails", async |_: Context| -> Result<Response> {
        Err(UnprocessableEntityException::new("No."))
    });

    let request = TestRequest::new();

    request.get("/missing").await.assert_status_code(404);
    request.get("/fails").await.assert_status_code(422);

    let statuses: Vec<Value> = lines().iter().map(|line| line["status"].clone()).collect();

    assert_eq!(statuses, [json!(404), json!(422)]);
}

#[tokio::test]
async fn the_paths_of_ignore_paths_are_not_written() {
    capture();
    Config::set("http.logger.ignore_paths", vec!["/health", "/public/*"]).unwrap();
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
    Route::get("/public/*", async |ctx: Context| ctx.response.send("ok"));
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));

    let request = TestRequest::new();

    request.get("/health").await;
    request.get("/public/site.css").await;
    request.get("/orders").await;

    let paths: Vec<Value> = lines().iter().map(|line| line["path"].clone()).collect();

    assert_eq!(paths, [json!("/orders")]);

    Config::set("http.logger.ignore_paths", vec!["*"]).unwrap();
    request.get("/orders").await;

    assert!(lines().is_empty());
}

#[tokio::test]
async fn the_log_is_off_without_enabled() {
    capture();
    Config::set("http.logger.enabled", false).unwrap();
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(200);

    assert!(lines().is_empty());
}

#[tokio::test]
async fn bytes_and_files_are_not_written() {
    capture();
    Route::get("/logo", async |ctx: Context| {
        ctx.response.send_bytes(vec![1, 2, 3], "image/png")
    });

    TestRequest::new()
        .get("/logo")
        .await
        .assert_status_code(200);

    let lines = lines();

    assert_eq!(lines[0]["response_body"], Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn every_log_of_a_request_has_its_id_in_the_middlewares_the_method_and_after() {
    use athenna_logger::LogLayer;
    use tracing_subscriber::layer::SubscriberExt;

    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(LogLayer)).unwrap();
    capture();
    Config::set("logging.default", "request").unwrap();
    Route::get("/orders/:id", async |ctx: Context| {
        Log::info(json!({ "msg": "method" }));

        ctx.response.send(json!({}))
    })
    .middleware(async |_: Context| {
        Log::info(json!({ "msg": "middleware" }));

        Ok(())
    })
    .interceptor(async |ctx: Context| {
        Log::info(json!({ "msg": "interceptor" }));

        Ok(ctx.response.body())
    })
    .terminator(async |_: Context| {
        Log::info(json!({ "msg": "terminator" }));

        Ok(())
    });

    TestRequest::new()
        .get("/orders/7")
        .await
        .assert_status_code(200);

    let lines = lines();
    let contexts: Vec<&Value> = lines.iter().map(|line| &line["context"]).collect();

    assert_eq!(lines.len(), 5, "{lines:?}");
    assert!(
        contexts[0]["id"].as_str().is_some_and(|id| id.len() == 36),
        "{lines:?}"
    );
    assert!(
        contexts
            .iter()
            .all(|context| context["id"] == contexts[0]["id"]),
        "{lines:?}"
    );
    assert!(
        contexts
            .iter()
            .all(|context| context["route"] == "/orders/:id" && context["method"] == "GET"),
        "{lines:?}"
    );
}

#[tokio::test]
async fn the_errors_of_ignore_codes_and_ignore_statuses_are_not_written() {
    let _ = DriverFactory::create_driver("memory", |channel| Memory { channel });

    Config::set(
        "logging.channels.exception",
        Channel::new("memory").level(Level::Trace).formatter("json"),
    )
    .unwrap();
    Config::set("app.prettify_exception", false).unwrap();
    Config::set("http.logger.enabled", false).unwrap();
    Config::set("http.logger.ignore_codes", vec!["E_ORDER_LOCKED"]).unwrap();
    Config::set("http.logger.ignore_statuses", vec![404]).unwrap();

    Route::get("/locked", async |_: Context| {
        Err(Exception::new("The order is locked.")
            .status(409)
            .code("E_ORDER_LOCKED"))
    });
    Route::get("/missing", async |_: Context| {
        Err(NotFoundException::new("The order was not found."))
    });
    Route::get("/changed", async |_: Context| {
        Err(Exception::new("The order changed.").status(409))
    });

    let request = TestRequest::new();

    request.get("/locked").await.assert_status_code(409);
    request.get("/missing").await.assert_status_code(404);
    assert!(lines().is_empty());

    request.get("/changed").await.assert_status_code(409);
    assert_eq!(lines().len(), 1);
}

#[tokio::test]
async fn an_error_in_the_middle_of_a_stream_is_written_unless_ignored() {
    let _ = DriverFactory::create_driver("memory", |channel| Memory { channel });

    Config::set(
        "logging.channels.exception",
        Channel::new("memory").level(Level::Trace).formatter("json"),
    )
    .unwrap();
    Config::set("app.prettify_exception", false).unwrap();
    Config::set("http.logger.enabled", false).unwrap();
    Config::set("http.logger.ignore_codes", vec!["E_ORDER_LOCKED"]).unwrap();

    Route::get("/orders/:code", async |ctx: Context| {
        let code: String = ctx.request.param("code")?;

        ctx.response
            .stream(async move |sender| {
                sender.send("first").await?;

                Err(Exception::new("The order is locked.")
                    .status(409)
                    .code(code))
            })
            .await
    });

    let request = TestRequest::new();

    assert_eq!(request.get("/orders/E_ORDER_LOCKED").await.text(), "first");
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(lines().is_empty());

    assert_eq!(request.get("/orders/E_ORDER_CHANGED").await.text(), "first");
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let lines = lines();

    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].to_string().contains("The order is locked."),
        "{lines:?}"
    );
}
