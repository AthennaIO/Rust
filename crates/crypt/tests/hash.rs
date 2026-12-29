//! Passwords hashed with Argon2id.

use std::pin::pin;
use std::task::{Context, Poll, Waker};

use athenna_config::prelude::*;
use athenna_crypt::Hashing;
use athenna_crypt::prelude::*;

#[tokio::test]
async fn checks_a_password_against_its_hash() {
    let hash = Hash::make("my password").await.unwrap();

    assert!(Hash::check("my password", &hash).await);
    assert!(!Hash::check("my Password", &hash).await);
    assert!(!Hash::check("", &hash).await);
}

#[tokio::test]
async fn each_hash_has_its_own_salt() {
    let first = Hash::make("my password").await.unwrap();
    let second = Hash::make("my password").await.unwrap();

    assert_ne!(first, second);
    assert!(Hash::check("my password", &second).await);
}

#[tokio::test]
async fn hashes_with_argon2id_and_the_cost_of_the_configuration() {
    let hash = Hash::make("my password").await.unwrap();

    assert!(
        hash.as_str().starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
        "{}",
        hash.as_str()
    );
}

#[tokio::test]
async fn tests_hash_with_the_lowest_cost() {
    Env::set("APP_ENV", "test");
    Config::clear();

    let hash = Hash::make("my password").await.unwrap();

    assert!(
        hash.as_str().starts_with("$argon2id$v=19$m=8,t=1,p=1$"),
        "{}",
        hash.as_str()
    );
    assert!(Hash::check("my password", &hash).await);
    assert!(!Hash::needs_rehash(&hash));
}

#[tokio::test]
async fn reads_the_cost_from_the_variables_of_laravel() {
    Env::set("ARGON_MEMORY", "8192");
    Env::set("ARGON_TIME", "3");
    Env::set("ARGON_THREADS", "2");
    Config::clear();

    let hashing = Config::get::<Hashing>();
    let hash = Hash::make("my password").await.unwrap();

    assert_eq!(
        (hashing.memory, hashing.time, hashing.threads),
        (8192, 3, 2)
    );
    assert!(
        hash.as_str().starts_with("$argon2id$v=19$m=8192,t=3,p=2$"),
        "{}",
        hash.as_str()
    );
}

#[tokio::test]
async fn a_cost_that_cannot_be_used_is_an_error() {
    Config::set("hashing.memory", 1).unwrap();

    let error = Hash::make("my password").await.unwrap_err();

    assert!(matches!(error, CryptError::Hashing { .. }));
    assert!(!error.to_string().contains("my password"));
}

#[tokio::test]
async fn an_old_hash_is_still_checked_after_the_cost_changes() {
    let hash = Hash::make("my password").await.unwrap();

    Config::set("hashing.time", 3).unwrap();

    assert!(Hash::check("my password", &hash).await);
    assert!(Hash::needs_rehash(&hash));

    let new = Hash::make("my password").await.unwrap();

    assert!(!Hash::needs_rehash(&new));
}

#[tokio::test]
async fn a_hash_that_is_not_valid_is_false_and_needs_a_rehash() {
    for saved in ["", "not a hash", "$argon2id$v=19$m=19456,t=2,p=1$broken"] {
        let hash = PasswordHash::from(saved.to_string());

        assert!(!Hash::check("my password", &hash).await, "{saved}");
        assert!(Hash::needs_rehash(&hash), "{saved}");
    }
}

#[tokio::test]
async fn a_hash_of_another_algorithm_needs_a_rehash() {
    let hash = Hash::make("my password").await.unwrap();
    let argon2i = PasswordHash::from(hash.as_str().replacen("$argon2id$", "$argon2i$", 1));

    assert!(Hash::needs_rehash(&argon2i));
}

#[tokio::test]
async fn the_hash_never_appears_in_a_log() {
    let hash = Hash::make("my password").await.unwrap();

    assert_eq!(format!("{hash:?}"), "PasswordHash(***)");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn many_passwords_at_once_are_all_hashed() {
    let tasks: Vec<_> = (0..8)
        .map(|index| tokio::spawn(async move { Hash::make(&format!("password {index}")).await }))
        .collect();

    for (index, task) in tasks.into_iter().enumerate() {
        let hash = task.await.unwrap().unwrap();

        assert!(Hash::check(&format!("password {index}"), &hash).await);
    }
}

#[test]
fn hashes_outside_of_a_runtime_too() {
    let mut make = pin!(Hash::make("my password"));
    let mut context = Context::from_waker(Waker::noop());

    let Poll::Ready(hash) = make.as_mut().poll(&mut context) else {
        panic!("it waited for a runtime that does not exist");
    };

    assert!(hash.unwrap().as_str().starts_with("$argon2id$"));
}

#[tokio::test]
async fn a_hash_that_costs_too_much_is_not_checked() {
    let hash = Hash::make("my password").await.unwrap();
    let expensive = PasswordHash::from(hash.as_str().replacen("t=2,", "t=3000000,", 1));
    let started = std::time::Instant::now();

    assert!(!Hash::check("my password", &expensive).await);
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[tokio::test]
async fn a_hash_up_to_8_times_the_cost_is_still_checked() {
    Config::set("hashing.time", 16).unwrap();

    let hash = Hash::make("my password").await.unwrap();

    Config::set("hashing.time", 2).unwrap();

    assert!(Hash::check("my password", &hash).await);
    assert!(Hash::needs_rehash(&hash));
}

#[tokio::test]
async fn a_hash_without_its_salt_or_its_output_needs_a_rehash() {
    let hash = Hash::make("my password").await.unwrap();
    let parts: Vec<&str> = hash.as_str().split('$').collect();
    let without_output = parts[..5].join("$");
    let without_salt = parts[..4].join("$");
    let short_salt = format!("{}$c2FsdHNhbHQ${}", parts[..4].join("$"), parts[5]);

    for broken in [without_output, without_salt, short_salt] {
        let hash = PasswordHash::from(broken.clone());

        assert!(!Hash::check("my password", &hash).await, "{broken}");
        assert!(Hash::needs_rehash(&hash), "{broken}");
    }
}

#[test]
fn a_cost_that_is_not_a_number_stops_the_boot() {
    Env::set("ARGON_MEMORY", "abc");

    let error = Config::load().unwrap_err();

    assert!(
        error.to_string().contains("`ARGON_MEMORY` must be"),
        "{error}"
    );
}
