//! Service providers.

use std::sync::{Mutex, PoisonError};

use athenna_common::prelude::*;
use athenna_ioc::__private::providers;
use athenna_ioc::prelude::*;

static RAN: Mutex<Vec<&str>> = Mutex::new(Vec::new());

fn ran() -> std::sync::MutexGuard<'static, Vec<&'static str>> {
    RAN.lock().unwrap_or_else(PoisonError::into_inner)
}

#[provider]
struct AppProvider;

impl Provider for AppProvider {
    async fn register(&self) -> Result<()> {
        ran().push("app register");
        Ok(())
    }

    async fn boot(&self) -> Result<()> {
        ran().push("app boot");
        Ok(())
    }

    async fn shutdown(&self) -> Result<()> {
        ran().push("app shutdown");
        Ok(())
    }
}

#[provider]
#[derive(Default)]
struct RoutesProvider {
    prefix: String,
}

impl Provider for RoutesProvider {
    async fn boot(&self) -> Result<()> {
        ran().push("routes boot");
        assert_eq!(self.prefix, "");
        Ok(())
    }

    fn applications(&self) -> Vec<Application> {
        vec![Application::Http]
    }
}

#[provider]
struct FailingProvider;

impl Provider for FailingProvider {
    async fn boot(&self) -> Result<()> {
        Err(Exception::new("the database is down"))
    }

    fn applications(&self) -> Vec<Application> {
        vec![Application::Cron]
    }
}

#[test]
fn finds_every_provider_of_an_application() {
    let http: Vec<_> = providers(Application::Http)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let console: Vec<_> = providers(Application::Console)
        .into_iter()
        .map(|(name, _)| name)
        .collect();

    assert_eq!(
        http,
        ["providers::AppProvider", "providers::RoutesProvider"]
    );
    assert_eq!(console, ["providers::AppProvider"]);
}

#[tokio::test]
async fn runs_what_each_provider_does() {
    let found = providers(Application::Http);

    for (_, provider) in &found {
        provider.register().await.unwrap();
    }

    for (_, provider) in &found {
        provider.boot().await.unwrap();
    }

    for (_, provider) in &found {
        provider.shutdown().await.unwrap();
    }

    assert_eq!(
        *RAN.lock().unwrap(),
        ["app register", "app boot", "routes boot", "app shutdown"]
    );
}

#[tokio::test]
async fn the_error_of_a_provider_comes_back() {
    let found = providers(Application::Cron);
    let failing = found
        .iter()
        .find(|(name, _)| name.ends_with("FailingProvider"))
        .unwrap();

    let error = failing.1.boot().await.unwrap_err();

    assert_eq!(error.message, "the database is down");
}
