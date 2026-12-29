//! `load_app` runs the providers of the console around the command. Its own binary,
//! because the providers are the ones of the program.

use std::sync::{Mutex, PoisonError};

use athenna_artisan::__private::run;
use athenna_artisan::prelude::*;
use athenna_common::prelude::*;
use athenna_ioc::prelude::*;
use pretty_assertions::assert_eq;

static CALLS: Mutex<Vec<&str>> = Mutex::new(Vec::new());

fn record(call: &'static str) {
    CALLS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(call);
}

#[provider]
struct ConsoleProvider;

impl Provider for ConsoleProvider {
    async fn register(&self) -> Result<()> {
        record("register");
        Ok(())
    }

    async fn boot(&self) -> Result<()> {
        record("boot");
        Ok(())
    }

    async fn shutdown(&self) -> Result<()> {
        record("shutdown");
        Ok(())
    }

    fn applications(&self) -> Vec<Application> {
        vec![Application::Console]
    }
}

#[provider]
struct HttpProvider;

impl Provider for HttpProvider {
    async fn boot(&self) -> Result<()> {
        record("http");
        Ok(())
    }

    fn applications(&self) -> Vec<Application> {
        vec![Application::Http]
    }
}

/// With the application.
#[command("with:app", load_app)]
struct WithApp;

impl Command for WithApp {
    async fn handle(&mut self) -> Result<()> {
        record("handle");
        Ok(())
    }
}

/// Without the application.
#[command("without:app")]
struct WithoutApp;

impl Command for WithoutApp {
    async fn handle(&mut self) -> Result<()> {
        record("handle");
        Ok(())
    }
}

/// Call another command with the application.
#[command("outer:app", load_app)]
struct OuterApp;

impl Command for OuterApp {
    async fn handle(&mut self) -> Result<()> {
        record("outer");
        Artisan::call("with:app").with_settings().await
    }
}

async fn parse(name: &str) -> u8 {
    let arguments = vec!["app".to_string(), name.to_string()];

    run(
        arguments,
        None,
        None,
        Box::new(std::io::sink()),
        Box::new(std::io::sink()),
    )
    .await
}

#[tokio::test]
async fn load_app_runs_the_providers_of_the_console() {
    assert_eq!(parse("without:app").await, 0);
    assert_eq!(std::mem::take(&mut *CALLS.lock().unwrap()), ["handle"]);

    assert_eq!(parse("with:app").await, 0);
    assert_eq!(
        std::mem::take(&mut *CALLS.lock().unwrap()),
        ["register", "boot", "handle", "shutdown"]
    );

    // A command that another one calls finds the application running.
    assert_eq!(parse("outer:app").await, 0);
    assert_eq!(
        std::mem::take(&mut *CALLS.lock().unwrap()),
        ["register", "boot", "outer", "handle", "shutdown"]
    );
}
