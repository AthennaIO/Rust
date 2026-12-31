//! The providers of the applications: their order, their applications and their shutdown.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use athenna_common::prelude::*;
use athenna_ioc::prelude::*;

static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static FAIL: AtomicBool = AtomicBool::new(false);

fn event(text: &str) {
    EVENTS.lock().unwrap().push(text.to_string());
}

fn events() -> Vec<String> {
    EVENTS.lock().unwrap().clone()
}

#[provider]
struct FirstProvider;

impl Provider for FirstProvider {
    async fn register(&self) -> Result<()> {
        event("first register");
        Ok(())
    }

    async fn boot(&self) -> Result<()> {
        event("first boot");
        Ok(())
    }

    async fn shutdown(&self) -> Result<()> {
        event("first shutdown");
        Ok(())
    }
}

#[provider]
struct SecondProvider;

impl Provider for SecondProvider {
    async fn register(&self) -> Result<()> {
        event("second register");
        Ok(())
    }

    async fn boot(&self) -> Result<()> {
        if FAIL.load(Ordering::SeqCst) {
            return Err(Exception::new("the database is down"));
        }

        event("second boot");
        Ok(())
    }

    async fn shutdown(&self) -> Result<()> {
        event("second shutdown");
        Ok(())
    }

    fn applications(&self) -> Vec<Application> {
        vec![Application::Http]
    }
}

#[provider]
struct WorkerProvider;

impl Provider for WorkerProvider {
    async fn boot(&self) -> Result<()> {
        event("worker boot");
        Ok(())
    }

    fn applications(&self) -> Vec<Application> {
        vec![Application::Worker]
    }
}

#[athenna_test::test]
async fn the_providers_of_the_application_boot_in_order_and_shut_down_in_reverse() {
    athenna_core::__private::with_applications(&[Application::Http], async {
        assert_eq!(
            events(),
            [
                "first register",
                "second register",
                "first boot",
                "second boot"
            ]
        );
    })
    .await;

    assert_eq!(&events()[4..], ["second shutdown", "first shutdown"]);
}

#[athenna_test::test]
async fn a_provider_of_another_application_does_not_boot() {
    athenna_core::__private::with_applications(&[Application::Console], async {
        assert_eq!(events(), ["first register", "first boot"]);
    })
    .await;
}

#[athenna_test::test]
async fn several_applications_share_one_boot() {
    athenna_core::__private::with_applications(&[Application::Http, Application::Worker], async {
        assert_eq!(
            events()
                .iter()
                .filter(|event| *event == "first boot")
                .count(),
            1
        );
        assert!(events().contains(&"worker boot".to_string()));
    })
    .await;
}

#[athenna_test::test]
async fn a_boot_that_fails_shuts_down_what_already_booted() {
    FAIL.store(true, Ordering::SeqCst);

    let failure = tokio::spawn(athenna_core::__private::with_applications(
        &[Application::Http],
        async {},
    ))
    .await
    .unwrap_err();
    let panic = failure.into_panic();
    let message = panic.downcast_ref::<String>().unwrap();

    assert!(
        message.contains("SecondProvider::boot() failed: the database is down"),
        "{message}"
    );
    assert_eq!(
        events(),
        [
            "first register",
            "second register",
            "first boot",
            "first shutdown"
        ]
    );
}

#[athenna_test::test]
async fn a_test_that_fails_still_shuts_the_providers_down() {
    let failure = tokio::spawn(athenna_core::__private::with_applications(
        &[Application::Http],
        async { panic!("the test failed") },
    ))
    .await
    .unwrap_err();

    assert!(failure.is_panic());
    assert_eq!(&events()[4..], ["second shutdown", "first shutdown"]);
}

#[athenna_test::test]
async fn fire_without_an_application_boots_every_provider() {
    athenna_core::Ignite::new().fire().await.unwrap();

    assert!(events().contains(&"worker boot".to_string()));
    assert!(events().contains(&"second boot".to_string()));
}
