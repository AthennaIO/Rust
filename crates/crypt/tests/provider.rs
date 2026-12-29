//! The check of the keys when the application starts.

use athenna_config::prelude::*;
use athenna_crypt::CryptProvider;
use athenna_ioc::__private::providers;
use athenna_ioc::prelude::*;

fn keys(key: &str, previous: &str) {
    Env::set("APP_KEY", key);
    Env::set("APP_PREVIOUS_KEYS", previous);
    Config::clear();
}

#[tokio::test]
async fn runs_in_every_kind_of_application() {
    for application in Application::all() {
        let names: Vec<_> = providers(application)
            .into_iter()
            .map(|(name, _)| name)
            .collect();

        assert!(
            names.contains(&"athenna_crypt::provider::CryptProvider"),
            "{names:?}"
        );
    }
}

#[tokio::test]
async fn accepts_a_good_key() {
    keys("base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=", "");

    assert!(CryptProvider.register().await.is_ok());
}

#[tokio::test]
async fn accepts_an_empty_key() {
    keys("", "");

    assert!(CryptProvider.register().await.is_ok());
}

#[tokio::test]
async fn refuses_a_short_key() {
    keys("short-key", "");

    let error = CryptProvider.register().await.unwrap_err();

    assert_eq!(
        error.message,
        "`APP_KEY` cannot be used: it has less than 32 bytes"
    );
}

#[tokio::test]
async fn refuses_a_short_previous_key() {
    keys("example-application-key-with-32-chars!", "old");

    let error = CryptProvider.register().await.unwrap_err();

    assert_eq!(
        error.message,
        "`APP_PREVIOUS_KEYS` cannot be used: it has less than 32 bytes"
    );
}

#[tokio::test]
async fn refuses_a_short_previous_key_even_without_a_key() {
    keys("", "old");

    assert!(CryptProvider.register().await.is_err());
}

#[tokio::test]
async fn refuses_a_cost_of_hashing_that_cannot_be_used() {
    keys("", "");
    Config::set("hashing.memory", 0).unwrap();

    let error = CryptProvider.register().await.unwrap_err();

    assert!(
        error
            .message
            .starts_with("the password could not be hashed"),
        "{}",
        error.message
    );
}
