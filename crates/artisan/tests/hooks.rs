//! The settings of a command: `env`, `load_app` and `stay_alive`, with a fake boot. Its
//! own binary, because the hooks are set once for the process.

use std::sync::{Mutex, PoisonError};

use athenna_artisan::__private::{Hooks, Running, Spec, run, set_hooks};
use athenna_artisan::prelude::*;
use athenna_common::prelude::*;
use pretty_assertions::assert_eq;

static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn calls() -> Vec<String> {
    std::mem::take(&mut *CALLS.lock().unwrap_or_else(PoisonError::into_inner))
}

fn before(spec: &'static Spec) -> Running {
    Box::pin(async move {
        CALLS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("before {} load_app={}", spec.name, spec.load_app));

        Ok(())
    })
}

fn after(spec: &'static Spec) -> Running {
    Box::pin(async move {
        CALLS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("after {}", spec.name));

        Ok(())
    })
}

/// Read the environment.
#[command("env:show", load_app, env = "test")]
struct EnvShow;

impl Command for EnvShow {
    async fn handle(&mut self) -> Result<()> {
        let env = athenna_config::env::<String, _>("APP_ENV", String::new());

        CALLS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("handle APP_ENV={env}"));

        Ok(())
    }
}

/// Fail.
#[command("fail")]
struct Fail;

impl Command for Fail {
    async fn handle(&mut self) -> Result<()> {
        CALLS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push("handle fail".to_string());

        Err(Exception::new("it failed"))
    }
}

async fn parse(arguments: &[&str]) -> u8 {
    let mut all = vec!["app".to_string()];

    all.extend(arguments.iter().map(ToString::to_string));

    run(
        all,
        None,
        None,
        Box::new(std::io::sink()),
        Box::new(std::io::sink()),
    )
    .await
}

#[tokio::test]
async fn runs_the_hooks_around_the_command_and_applies_its_settings() {
    assert!(set_hooks(Hooks { before, after }));

    assert_eq!(parse(&["env:show"]).await, 0);
    assert_eq!(
        calls(),
        [
            "before env:show load_app=true",
            "handle APP_ENV=test",
            "after env:show"
        ]
    );

    assert_eq!(parse(&["env:show", "--env", "local"]).await, 0);
    assert_eq!(
        calls(),
        [
            "before env:show load_app=true",
            "handle APP_ENV=local",
            "after env:show"
        ]
    );

    assert_eq!(parse(&["fail"]).await, 1);
    assert_eq!(
        calls(),
        ["before fail load_app=false", "handle fail", "after fail"]
    );

    // A mistake in the arguments stops before the boot.
    assert_eq!(parse(&["fail", "--nope"]).await, 1);
    assert!(calls().is_empty());

    // `Artisan::call()` skips the settings, unless `.with_settings()`.
    athenna_config::Env::set("APP_ENV", "");
    Artisan::call("env:show").await.unwrap();
    assert_eq!(calls(), ["handle APP_ENV="]);

    Artisan::call("env:show").with_settings().await.unwrap();
    assert_eq!(
        calls(),
        [
            "before env:show load_app=true",
            "handle APP_ENV=test",
            "after env:show"
        ]
    );

    // A route has the same settings.
    Artisan::route("hello", async |_| {
        let env = athenna_config::env::<String, _>("APP_ENV", String::new());

        CALLS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("handle APP_ENV={env}"));

        Ok(())
    })
    .load_app()
    .env("world");

    // A value that does not fit fails when the route reads it, so after the boot.
    Artisan::route("count", async |command| {
        let _: u32 = command.option("limit")?;

        Ok(())
    })
    .option("--limit <limit>", "How many.");

    assert_eq!(parse(&["count", "--limit", "many"]).await, 1);
    assert_eq!(calls(), ["before count load_app=false", "after count"]);

    athenna_config::Env::set("APP_ENV", "");
    assert_eq!(parse(&["hello"]).await, 0);
    assert_eq!(
        calls(),
        [
            "before hello load_app=true",
            "handle APP_ENV=world",
            "after hello"
        ]
    );
}
