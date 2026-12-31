//! Answers that go out in pieces: a text, server-sent events, a list in JSON and a
//! download.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_common::stream::{self, StreamExt};
use athenna_config::prelude::*;
use athenna_http::ExceptionHandler;
use athenna_http::prelude::*;
use athenna_http::sse::Event;

/// The errors that the handler of errors saw.
static REPORTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A handler that keeps the errors it sees, and answers as Athenna.
pub struct Keeper;

impl ExceptionHandler for Keeper {
    async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
        REPORTED.lock().unwrap().push(ctx.error.message.clone());

        HttpExceptionHandler.handle(ctx).await
    }
}

fn reported() -> Vec<String> {
    REPORTED.lock().unwrap().clone()
}

/// Wait for what runs in tasks of its own after the answer.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(100)).await;
}

#[tokio::test]
async fn a_text_goes_out_in_pieces_without_a_size() {
    Route::get("/chat", async |ctx: Context| {
        ctx.response
            .stream(async |sender| {
                for word in ["Hello", ", ", "Ana"] {
                    sender.send(word).await?;
                }

                Ok(())
            })
            .await
    });
    Route::get("/summary", async |ctx: Context| {
        ctx.response
            .stream_from(stream::iter(["# Summary\n", "All sent."]))
            .content_type("text/markdown")
            .await
    });

    let response = TestRequest::new().get("/chat").await;

    response
        .assert_status_code(200)
        .assert_header_contains(json!({
            "content-type": "text/plain; charset=utf-8",
            "x-accel-buffering": "no",
        }))
        .assert_header_not_contains_key("content-length");
    assert_eq!(response.text(), "Hello, Ana");

    let response = TestRequest::new().get("/summary").await;

    response.assert_header_contains(json!({ "content-type": "text/markdown" }));
    assert_eq!(response.text(), "# Summary\nAll sent.");
}

#[tokio::test]
async fn an_event_stream_follows_the_standard_of_the_browser() {
    Route::get("/progress", async |ctx: Context| {
        ctx.response
            .event_stream(async |sender| {
                sender.send(json!({ "percent": 50 })).await?;
                sender.send("first\nsecond").await?;
                sender.send(Event::new("done", "ok").id("2")).await
            })
            .end_with(Event::new("end", json!({})))
            .await
    });

    let response = TestRequest::new().get("/progress").await;

    response.assert_header_contains(json!({
        "content-type": "text/event-stream",
        "cache-control": "no-cache",
        "x-accel-buffering": "no",
    }));
    assert_eq!(
        response.text(),
        "data: {\"percent\":50}\n\n\
         data: first\ndata: second\n\n\
         event: done\nid: 2\ndata: ok\n\n\
         event: end\ndata: {}\n\n"
    );
    assert_eq!(
        response.events(),
        [
            json!({ "event": "message", "data": { "percent": 50 }, "id": null }),
            json!({ "event": "message", "data": "first\nsecond", "id": null }),
            json!({ "event": "done", "data": "ok", "id": "2" }),
            json!({ "event": "end", "data": {}, "id": null }),
        ]
    );
}

#[tokio::test]
async fn an_event_with_a_line_break_in_its_name_is_skipped_and_reported() {
    HttpKernel::register_exception_handler(Keeper);
    Route::get("/events", async |ctx: Context| {
        ctx.response
            .event_stream_from(stream::iter([
                Event::new("bad\nname", "injected"),
                Event::message("kept").id("1"),
                Event::message("skipped").id("2\r"),
            ]))
            .await
    });

    let response = TestRequest::new().get("/events").await;

    settle().await;
    assert_eq!(response.text(), "id: 1\ndata: kept\n\n");
    assert_eq!(
        reported(),
        [
            "The name of an event cannot have a line break: \"bad\\nname\".",
            "The id of an event cannot have a line break: \"2\\r\".",
        ]
    );
}

#[tokio::test]
async fn take_events_reads_an_endless_stream_and_the_closure_stops() {
    static SENT: AtomicUsize = AtomicUsize::new(0);
    static ENDED: AtomicUsize = AtomicUsize::new(0);

    HttpKernel::register_exception_handler(Keeper);
    Route::get("/clock", async |ctx: Context| {
        ctx.response
            .event_stream(async |sender| {
                for tick in 1.. {
                    sender.send(json!({ "tick": tick })).await?;
                    SENT.fetch_add(1, Ordering::SeqCst);
                }

                Ok(())
            })
            .await
    })
    .terminator(async |_: Context| {
        ENDED.fetch_add(1, Ordering::SeqCst);

        Ok(())
    });

    let response = TestRequest::new().get("/clock").take_events(3).await;

    assert_eq!(response.events().len(), 3);
    assert_eq!(response.events()[2]["data"], json!({ "tick": 3 }));

    settle().await;

    let sent = SENT.load(Ordering::SeqCst);

    settle().await;

    // The closure stopped: 16 events wait at most, and it never sent again.
    assert!(sent < 3 + 16 + 2, "{sent}");
    assert_eq!(SENT.load(Ordering::SeqCst), sent);
    assert_eq!(ENDED.load(Ordering::SeqCst), 1);
    // A client that goes away is not an error.
    assert!(reported().is_empty(), "{:?}", reported());
}

#[tokio::test]
async fn a_quiet_event_stream_sends_a_comment_to_keep_its_connection() {
    Route::get("/quiet", async |ctx: Context| {
        ctx.response
            .event_stream(async |sender| {
                tokio::time::sleep(Duration::from_millis(250)).await;
                sender.send("late").await
            })
            .keep_alive(Duration::from_millis(100))
            .await
    });

    let response = TestRequest::new().get("/quiet").await;

    assert!(
        response.text().starts_with(": keep-alive\n\n"),
        "{}",
        response.text()
    );
    assert!(response.text().ends_with("data: late\n\n"));
    assert_eq!(
        response.events(),
        [json!({ "event": "message", "data": "late", "id": null })]
    );
}

#[tokio::test]
async fn a_json_stream_is_a_list_and_may_be_inside_a_key() {
    Route::get("/orders", async |ctx: Context| {
        let orders = stream::iter(1..=3).map(|id| json!({ "id": id }));

        ctx.response.json_stream(orders).await
    });
    Route::get("/names", async |ctx: Context| {
        let names = stream::iter(["Ana", "Lima"]).map(Ok::<_, Exception>);

        ctx.response.try_json_stream(names).key("names\"list").await
    });
    Route::get("/none", async |ctx: Context| {
        ctx.response.json_stream(stream::empty::<Value>()).await
    });

    TestRequest::new()
        .get("/orders")
        .await
        .assert_header_contains(json!({ "content-type": "application/json; charset=utf-8" }))
        .assert_body_deep_equal(json!([{ "id": 1 }, { "id": 2 }, { "id": 3 }]));
    TestRequest::new()
        .get("/names")
        .await
        .assert_body_deep_equal(json!({ "names\"list": ["Ana", "Lima"] }));
    TestRequest::new()
        .get("/none")
        .await
        .assert_body_deep_equal(json!([]));
}

#[tokio::test]
async fn an_error_in_the_middle_cuts_the_answer_and_reaches_the_handler() {
    HttpKernel::register_exception_handler(Keeper);
    Route::get("/orders", async |ctx: Context| {
        let orders = stream::iter(1..=3).map(|id| match id {
            3 => Err(Exception::new("The database went away.")),
            id => Ok(json!({ "id": id })),
        });

        ctx.response.try_json_stream(orders).await
    });
    Route::get("/chat", async |ctx: Context| {
        ctx.response
            .stream(async |sender| {
                sender.send("Hello").await?;

                panic!("the model failed");
            })
            .await
    });

    let response = TestRequest::new().get("/orders").await;

    // The status was already given, and the list never closes.
    response.assert_status_code(200);
    assert_eq!(response.text(), r#"[{"id":1},{"id":2}"#);

    let response = TestRequest::new().get("/chat").await;

    assert_eq!(response.text(), "Hello");

    settle().await;
    assert_eq!(
        reported(),
        [
            "The database went away.",
            "The request stopped: it panicked with message \"the model failed\".",
        ]
    );
}

#[tokio::test]
async fn a_download_has_its_name_and_the_type_of_its_name() {
    Route::get("/export", async |ctx: Context| {
        let rows = stream::iter(1..=2).map(|id| format!("{id},Ana\n"));

        ctx.response.download_stream("users.csv", rows).await
    });
    Route::get("/report", async |ctx: Context| {
        let pieces = stream::iter([Ok::<_, Exception>("%PDF")]);

        ctx.response
            .try_download_stream("résumé 1.pdf", pieces)
            .content_type("application/octet-stream")
            .await
    });

    let response = TestRequest::new().get("/export").await;

    response.assert_header_contains(json!({
        "content-type": "text/csv; charset=utf-8",
        "content-disposition": "attachment; filename=\"users.csv\"",
    }));
    assert_eq!(response.text(), "1,Ana\n2,Ana\n");

    let response = TestRequest::new().get("/report").await;

    response.assert_header_contains(json!({ "content-type": "application/octet-stream" }));
    assert!(
        response
            .header("content-disposition")
            .unwrap()
            .contains("filename*=UTF-8''r%C3%A9sum%C3%A9%201.pdf"),
        "{:?}",
        response.header("content-disposition")
    );
    assert_eq!(response.text(), "%PDF");
}

#[tokio::test]
async fn the_body_of_a_request_goes_on_as_a_download() {
    Route::post("/echo", async |ctx: Context| {
        ctx.response
            .try_download_stream("echo.bin", ctx.request.stream()?)
            .await
    })
    .stream_body();

    let response = TestRequest::new()
        .post("/echo")
        .body(json!({ "pieces": [1, 2] }))
        .await;

    assert_eq!(response.text(), r#"{"pieces":[1,2]}"#);
}

#[tokio::test]
async fn a_head_never_starts_the_closure_and_a_given_answer_stays() {
    static STARTED: AtomicBool = AtomicBool::new(false);

    Route::get("/chat", async |ctx: Context| {
        ctx.response
            .stream(async |sender| {
                STARTED.store(true, Ordering::SeqCst);
                sender.send("never").await
            })
            .await
    });
    Route::get("/twice", async |ctx: Context| {
        ctx.response.send("first")?;
        ctx.response
            .stream(async |sender| {
                STARTED.store(true, Ordering::SeqCst);
                sender.send("never").await
            })
            .await
    });

    let response = TestRequest::new().head("/chat").await;

    response.assert_status_code(200);
    assert_eq!(response.text(), "");

    let response = TestRequest::new().get("/twice").await;

    assert_eq!(response.text(), "first");

    settle().await;
    assert!(!STARTED.load(Ordering::SeqCst));
}

#[tokio::test]
async fn the_closure_runs_after_the_method_with_the_host_of_the_request() {
    // Any host is answered in the environment `test`.
    Config::set("app.environment", "test").unwrap();
    Config::set("app.url", "https://app.example.com").unwrap();
    Route::get("/orders/:id", async |ctx: Context| {
        ctx.response.send(json!({}))
    })
    .name("orders.show");
    Route::get("/links", async |ctx: Context| {
        ctx.response
            .stream(async |sender| {
                // Longer than the timeout of the route, which only counts the method.
                tokio::time::sleep(Duration::from_millis(300)).await;
                sender
                    .send(Route::url("orders.show", json!({ "id": 7 }))?)
                    .await
            })
            .await
    })
    .timeout(Duration::from_millis(100));

    let response = TestRequest::new()
        .get("/links")
        .header("Host", "example.com")
        .await;

    response.assert_status_code(200);
    assert_eq!(response.text(), "http://example.com/orders/7");
}

#[tokio::test]
async fn the_session_is_saved_before_the_stream_begins() {
    Env::set(
        "APP_KEY",
        "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=",
    );
    Config::set("http.session.driver", "memory").unwrap();
    Route::get("/start", async |ctx: Context| {
        ctx.session.put("step", "started")?;

        let session = ctx.session.clone();

        ctx.response
            .stream(async move |sender| {
                let refused = session.put("inside", true).unwrap_err();

                sender.send(refused.code.clone()).await
            })
            .await
    })
    .middleware("session");

    let response = TestRequest::new().get("/start").await;

    assert_eq!(response.text(), "E_SESSION_SAVED");
    response
        .assert_session_has("step", "started")
        .assert_session_missing("inside");
}

#[tokio::test]
async fn interceptors_leave_a_stream_as_it_is_and_terminators_run_once_after_it() {
    static ENDED: AtomicUsize = AtomicUsize::new(0);

    Server::intercept(async |_: Context| Ok(json!("changed")));
    Server::terminate(async |_: Context| {
        ENDED.fetch_add(1, Ordering::SeqCst);

        Ok(())
    });
    Route::get("/chat", async |ctx: Context| {
        ctx.response
            .stream(async |sender| sender.send("as it is").await)
            .await
    });

    let response = TestRequest::new().get("/chat").await;

    assert_eq!(response.text(), "as it is");
    assert_eq!(ENDED.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_error_after_the_stream_keeps_it_as_the_first_answer() {
    HttpKernel::register_exception_handler(Keeper);
    Route::get("/export", async |ctx: Context| {
        ctx.response
            .download_stream("users.csv", stream::iter(["name\n"]))
            .await?;

        Err(Exception::new("The export was not logged."))
    });

    // As after `send()`: the first answer stays, and the error reaches the handler.
    let response = TestRequest::new().get("/export").await;

    response.assert_status_code(200);
    assert_eq!(response.text(), "name\n");
    assert_eq!(reported(), ["The export was not logged."]);
}

#[tokio::test]
async fn a_middleware_that_fails_after_a_stream_answers_alone() {
    static STARTED: AtomicBool = AtomicBool::new(false);

    Route::get("/events", async |ctx: Context| {
        ctx.response
            .event_stream(async |sender| {
                STARTED.store(true, Ordering::SeqCst);
                sender.send("never").await
            })
            .await
    })
    .middleware(async |ctx: Context| -> Result<()> {
        ctx.next().await;

        Err(Exception::new("The feed is closed.").status(409))
    });

    let response = TestRequest::new().get("/events").await;

    // The error takes the place of the stream, without its headers.
    response
        .assert_status_code(409)
        .assert_header_contains(json!({ "content-type": "application/json; charset=utf-8" }))
        .assert_header_not_contains_key("cache-control")
        .assert_header_not_contains_key("x-accel-buffering");

    settle().await;
    assert!(!STARTED.load(Ordering::SeqCst));
}

#[cfg(feature = "storage")]
#[tokio::test]
async fn a_file_of_a_disk_goes_out_as_a_download() {
    use athenna_storage::{DiskConfig, Storage};

    let big = "Ana,Lima\n".repeat(4000);

    Config::set("storage.disks.reports", DiskConfig::fake()).unwrap();
    Storage::disk("reports")
        .unwrap()
        .put("monthly.csv", big.clone())
        .await
        .unwrap();
    Route::get("/reports/monthly", async |ctx: Context| {
        let file = Storage::disk("reports")?.get_stream("monthly.csv").await?;

        ctx.response.try_download_stream("monthly.csv", file).await
    });

    let response = TestRequest::new().get("/reports/monthly").await;

    response.assert_header_contains(json!({
        "content-type": "text/csv; charset=utf-8",
        "content-disposition": "attachment; filename=\"monthly.csv\"",
    }));
    assert_eq!(response.text(), big);
}
