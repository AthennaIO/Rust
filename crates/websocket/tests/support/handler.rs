//! A handler of errors that keeps what it receives.

#![allow(clippy::unwrap_used, dead_code, missing_docs)]

use std::sync::Mutex;
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_http::ExceptionHandler;
use athenna_http::prelude::*;

static REPORTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Keeper;

impl ExceptionHandler for Keeper {
    async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
        REPORTED.lock().unwrap().push(ctx.error.message.clone());

        HttpExceptionHandler.handle(ctx).await
    }
}

pub fn keep_errors() {
    HttpKernel::register_exception_handler(Keeper);
}

/// Tell if an error with this text was reported. The tests of a file share the list.
pub async fn was_reported(text: &str) -> bool {
    tokio::time::sleep(Duration::from_millis(100)).await;

    REPORTED
        .lock()
        .unwrap()
        .iter()
        .any(|each| each.contains(text))
}
