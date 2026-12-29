//! A handler of the project for the errors of the commands. Its own binary, because the
//! handler counts for the whole program.

use std::sync::{Mutex, PoisonError};

use athenna_artisan::__private::run;
use athenna_artisan::ExceptionHandler;
use athenna_artisan::prelude::*;
use athenna_common::prelude::*;
use pretty_assertions::assert_eq;

static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Handler;

impl ExceptionHandler for Handler {
    async fn handle(&self, error: &Exception) {
        SEEN.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("{} {}", error.code, error.message));
    }
}

/// Fail on purpose.
#[command("fail")]
struct Fail;

impl Command for Fail {
    async fn handle(&mut self) -> Result<()> {
        Err(Exception::new("it failed").code("E_FAILED"))
    }
}

#[tokio::test]
async fn the_handler_of_the_project_receives_the_error() {
    ConsoleKernel::register_exception_handler(Handler);

    let arguments = vec!["app".to_string(), "fail".to_string()];
    let code = run(
        arguments,
        None,
        None,
        Box::new(std::io::sink()),
        Box::new(std::io::sink()),
    )
    .await;

    assert_eq!(code, 1);
    assert_eq!(*SEEN.lock().unwrap(), ["E_FAILED it failed"]);

    // `Artisan::call()` gives the error back, without the handler.
    let error = Artisan::call("fail").await.unwrap_err();

    assert_eq!(error.code, "E_FAILED");
    assert_eq!(SEEN.lock().unwrap().len(), 1);
}
