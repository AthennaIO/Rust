//! `Config::load()`, which the boot of the application runs. Every section of this file
//! is checked by it, so they are written for these tests only.

use athenna_common::Exception;
use athenna_config::prelude::*;

/// A value that must never appear in a message.
const SENTINEL: &str = "sentinel-7f3a";

#[section("boot.mail")]
#[derive(Debug)]
struct Mail {
    #[env("BOOT_MAIL_HOST", required)]
    host: String,

    #[env("BOOT_MAIL_PORT", default = 25)]
    port: u16,

    #[env("BOOT_MAIL_SECURE", default = false)]
    secure: bool,

    #[env("BOOT_MAIL_PASSWORD", required)]
    password: Secret<String>,
}

#[section("boot.queue")]
#[derive(Debug)]
struct Queue {
    #[default]
    workers: u8,
}

#[config]
fn queue() -> Queue {
    Queue {
        workers: env("BOOT_QUEUE_WORKERS", 2),
    }
}

/// Every place a message of `error` goes, which must not have the sentinel.
fn assert_hidden(error: &ConfigError) {
    let exception = Exception::from(error.clone());
    let places = [
        error.to_string(),
        format!("{error:?}"),
        exception.to_json().to_string(),
        format!("{exception:?}"),
    ];

    for text in places {
        assert!(!text.contains(SENTINEL), "the value is in: {text}");
    }
}

fn valid_environment() {
    Env::set("BOOT_MAIL_HOST", "smtp.example.com");
    Env::set("BOOT_MAIL_PASSWORD", SENTINEL);
}

#[test]
fn a_valid_environment_boots() {
    valid_environment();

    Config::load().unwrap();

    let mail = Config::get::<Mail>();

    assert_eq!(mail.host, "smtp.example.com");
    assert_eq!(mail.port, 25);
    assert!(!mail.secure);
    assert_eq!(mail.password.expose(), SENTINEL);
    assert_eq!(Config::get::<Queue>().workers, 2);
}

#[test]
fn lists_every_problem_at_once_without_the_values() {
    Env::set("BOOT_MAIL_PORT", SENTINEL);
    Env::set("BOOT_MAIL_SECURE", SENTINEL);
    Env::set("BOOT_QUEUE_WORKERS", SENTINEL);

    let error = Config::load().unwrap_err();

    assert_eq!(
        error.to_string(),
        "the environment is invalid:\n  \
           - `BOOT_MAIL_HOST` is required, but is not set\n  \
           - `BOOT_MAIL_PORT` must be a whole number from 0 to 65535\n  \
           - `BOOT_MAIL_SECURE` must be `true` or `false`\n  \
           - `BOOT_MAIL_PASSWORD` is required, but is not set\n  \
           - `BOOT_QUEUE_WORKERS` must be a whole number from 0 to 255"
    );
    assert_hidden(&error);
}

#[test]
fn the_boot_reads_again_a_section_that_was_read_before() {
    let before = Config::get::<Mail>();

    assert_eq!(
        before.host, "",
        "before the boot, a missing value takes its default"
    );

    valid_environment();
    Config::load().unwrap();

    assert_eq!(Config::get::<Mail>().host, "smtp.example.com");
}

#[test]
fn a_change_with_a_wrong_value_never_shows_it() {
    valid_environment();

    let errors = [
        Config::set("boot.mail.port", SENTINEL).unwrap_err(),
        Config::set("boot.mail.secure", SENTINEL).unwrap_err(),
        Config::set("boot.mail.hots", SENTINEL).unwrap_err(),
        Config::set("boot.mail", SENTINEL).unwrap_err(),
        Config::push("boot.mail.host", SENTINEL).unwrap_err(),
        Config::set("boot.mail.port", format!("abc, expected {SENTINEL}")).unwrap_err(),
    ];

    for error in &errors {
        assert_hidden(error);
    }
}

#[test]
fn the_secrets_stay_hidden_in_the_debug_of_a_section() {
    valid_environment();

    let mail = Config::get::<Mail>();

    assert!(!format!("{mail:?}").contains(SENTINEL));
    assert!(!serde_json::to_string(&*mail).unwrap().contains(SENTINEL));
}

#[test]
fn the_process_gets_the_variables_only_through_the_boot() {
    valid_environment();

    let variables = Env::variables();

    assert!(
        variables
            .iter()
            .any(|(name, value)| name == "BOOT_MAIL_PASSWORD" && value.expose() == SENTINEL)
    );
    assert!(!format!("{variables:?}").contains(SENTINEL));
}
