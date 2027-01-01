//! What a request keeps is freed with it, and a request whose client left still ends.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use athenna_http::prelude::*;

static FREED: AtomicUsize = AtomicUsize::new(0);

/// A value that keeps the request it is in.
struct Keeps {
    _request: Request,
    _response: Response,
    _session: Session,
}

impl Drop for Keeps {
    fn drop(&mut self) {
        FREED.fetch_add(1, Ordering::SeqCst);
    }
}

impl serde::Serialize for Keeps {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_unit()
    }
}

#[tokio::test]
async fn a_value_of_the_data_that_keeps_the_request_is_freed() {
    Route::get("/keeps", async |ctx: Context| {
        ctx.data.set(
            "keeps",
            Keeps {
                _request: ctx.request.clone(),
                _response: ctx.response.clone(),
                _session: ctx.session.clone(),
            },
        );

        ctx.response.send("ok")
    });

    let response = TestRequest::new().get("/keeps").await;

    response.assert_status_code(200);
    drop(response);
    tokio::task::yield_now().await;

    assert_eq!(FREED.load(Ordering::SeqCst), 1);
}

/// The span that the method ran in after its client left.
static AFTER: Mutex<Vec<Option<&'static str>>> = Mutex::new(Vec::new());

#[tokio::test]
async fn a_method_whose_client_left_ends_inside_its_request() {
    use tracing_subscriber::layer::SubscriberExt;

    tracing::subscriber::set_global_default(
        tracing_subscriber::registry().with(athenna_logger::LogLayer),
    )
    .unwrap();
    Route::get("/slow", async |ctx: Context| {
        tokio::time::sleep(Duration::from_millis(60)).await;

        AFTER
            .lock()
            .unwrap()
            .push(tracing::Span::current().metadata().map(|data| data.name()));

        ctx.response.send("ok")
    });

    let request = async { TestRequest::new().get("/slow").await };

    assert!(
        tokio::time::timeout(Duration::from_millis(20), request)
            .await
            .is_err()
    );
    tokio::time::sleep(Duration::from_millis(120)).await;

    assert_eq!(*AFTER.lock().unwrap(), [Some("request")]);
}
