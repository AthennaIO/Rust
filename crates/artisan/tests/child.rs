//! Commands in another process: `Artisan::call_in_child()`, `TestCommand` and `TestOutput`.
//! The process is the example `console`, which Cargo builds with the tests.
#![cfg(feature = "testing")]

use std::path::PathBuf;

use athenna_artisan::prelude::*;
use athenna_common::CommandOutput;
use athenna_config::Env;
use pretty_assertions::assert_eq;

/// The binary of the example `console`, in `target/debug/examples`. Cargo builds it with
/// the tests of the package, but not with `--test child` alone.
#[allow(clippy::unwrap_used, clippy::panic)]
fn console() -> PathBuf {
    let name = format!("console{}", std::env::consts::EXE_SUFFIX);

    std::env::current_exe()
        .unwrap()
        .ancestors()
        .map(|folder| folder.join("examples").join(&name))
        .find(|path| path.is_file())
        .unwrap_or_else(|| {
            panic!("build the example first: cargo build -p athenna-artisan --example console")
        })
}

/// Run the next commands of `TestCommand` with the example.
fn with_console() {
    TestCommand::set_artisan_path(console());
}

#[tokio::test]
async fn call_in_child_runs_a_command() {
    let output = Artisan::call_in_child("simple")
        .path(console())
        .await
        .unwrap();

    assert_eq!(
        output,
        CommandOutput {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: Some(0),
        }
    );
}

#[tokio::test]
async fn call_in_child_splits_the_text_as_a_shell() {
    let output = Artisan::call_in_child("hello 'Ana Lima'")
        .path(console())
        .await
        .unwrap();

    assert_eq!(output.stdout, "[  info  ] Hello, Ana Lima!");
    assert_eq!(output.exit_code, Some(0));
}

#[tokio::test]
async fn a_command_that_fails_is_not_an_error() {
    let output = Artisan::call_in_child("plugin --throw")
        .path(console())
        .await
        .unwrap();

    assert_eq!(output.exit_code, Some(1));
    assert!(
        output.stderr.contains("This is a test error"),
        "{}",
        output.stderr
    );
}

#[tokio::test]
async fn call_in_child_fails_with_open_quotes_or_without_the_program() {
    let quotes = Artisan::call_in_child("hello 'Ana")
        .path(console())
        .await
        .unwrap_err();
    let missing = Artisan::call_in_child("simple")
        .path("missing/console")
        .await
        .unwrap_err();

    assert_eq!(quotes.code, "E_INVALID_ARGUMENTS");
    assert!(missing.to_string().contains("missing/console"), "{missing}");
}

#[tokio::test]
async fn key_generate_shows_a_key_without_writing_it() {
    with_console();

    let output = TestCommand::run("key:generate --show").await;

    output.assert_succeeded();
    output
        .stdout()
        .assert_log_matches(r"^base64:[A-Za-z0-9+/]{43}=$");
}

#[tokio::test]
async fn a_path_with_spaces_runs() {
    let folder = std::env::temp_dir().join(format!("athenna artisan {}", std::process::id()));
    let copy = folder.join(format!("my console{}", std::env::consts::EXE_SUFFIX));

    std::fs::create_dir_all(&folder).unwrap();
    std::fs::copy(console(), &copy).unwrap();

    let output = Artisan::call_in_child("hello Ana").path(&copy).await;

    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(output.unwrap().stdout, "[  info  ] Hello, Ana!");
}

#[tokio::test]
async fn without_a_binary_of_the_application_call_in_child_fails() {
    // This package has no binary, so the program is the one of the tests.
    let error = Artisan::call_in_child("simple").await.unwrap_err();

    assert_eq!(error.code, "E_NO_BINARY");
}

#[test]
fn the_debug_of_a_call_leaves_the_input_out() {
    let call = Artisan::call_in_child("user:create").input("s3cr3t\n");
    let run = TestCommand::run("user:create").input("s3cr3t\n");

    assert!(!format!("{call:?}").contains("s3cr3t"), "{call:?}");
    assert!(!format!("{run:?}").contains("s3cr3t"), "{run:?}");
}

#[tokio::test]
async fn the_child_receives_the_variables_of_athenna() {
    Env::set("APP_ENV", "test");
    Env::set("GREETING", "Olá");

    let output = Artisan::call_in_child("environment")
        .path(console())
        .await
        .unwrap();

    assert_eq!(output.stdout, "[  info  ] test Olá");
}

#[tokio::test]
async fn the_input_answers_the_questions() {
    with_console();

    let answered = TestCommand::run("ask").input("Ana\nyes\n").await;
    let unanswered = TestCommand::run("ask").await;

    answered.assert_succeeded();
    answered.assert_logged("[  success  ] Ana created (admin: true)");
    unanswered.assert_exit_code(1);
    unanswered
        .stderr()
        .assert_logged("the question `What is your name?` has no answer");
}

#[tokio::test]
async fn runs_commands_with_the_binary_of_the_tests() {
    with_console();

    let output = TestCommand::run("plugin").await;

    output.assert_succeeded();
    output.assert_logged("Hello stdout world!");
    output.assert_logged("Hello stderr world!");
    output.stdout().assert_logged("Hello stdout world!");
    output.stderr().assert_logged("Hello stderr world!");
    output.assert_not_logged("Not logged message");
    output.stdout().assert_not_logged("Hello stderr world!");
    output.stderr().assert_not_logged("Hello stdout world!");
}

#[tokio::test]
async fn the_logs_match_regular_expressions() {
    with_console();

    let output = TestCommand::run("plugin").await;

    output.assert_log_matches(r"Hello \w+ world!");
    output.stdout().assert_log_matches(r"Hello stdout world!");
    output.stderr().assert_log_matches(r"Hello stderr world!");
    output.assert_log_not_matches(r"Not logged message");
    output.stdout().assert_log_not_matches(r"stderr");
    output.stderr().assert_log_not_matches(r"stdout");
}

#[tokio::test]
async fn the_exit_code_is_checked() {
    with_console();

    let succeeded = TestCommand::run("plugin").await;
    let failed = TestCommand::run("plugin --throw").await;

    succeeded.assert_exit_code(0);
    succeeded.assert_is_not_exit_code(1);
    failed.assert_failed();
    failed.assert_exit_code(1);
    failed.assert_is_not_exit_code(0);
}

#[tokio::test]
async fn the_output_is_there_as_it_was_written() {
    with_console();

    let output = TestCommand::run("plugin").await;

    assert_eq!(output.output.stdout, "Hello stdout world!");
    assert_eq!(output.output.stderr, "Hello stderr world!");
    assert_eq!(output.output.exit_code, Some(0));
}

#[tokio::test]
async fn the_asserts_leave_the_colors_out() {
    with_console();
    Env::set("FORCE_COLOR", "1");

    let output = TestCommand::run("hello Ana").await;

    assert!(
        output.output.stdout.contains("\u{1b}["),
        "{:?}",
        output.output.stdout
    );
    output.assert_logged("[  info  ] Hello, Ana!");
}

#[tokio::test]
async fn path_runs_another_binary_once() {
    let output = TestCommand::run("hello Ana").path(console()).await;

    output.assert_logged("Hello, Ana!");
}

#[tokio::test]
#[should_panic(expected = "TestCommand::set_artisan_path")]
async fn without_a_binary_the_test_fails() {
    // This package has no binary, so Cargo gives none to its tests.
    let _ = TestCommand::run("simple").await;
}

#[tokio::test]
#[should_panic(expected = "expected stdout or stderr to have \"Not logged message\"")]
async fn assert_logged_fails_without_the_text() {
    with_console();

    TestCommand::run("plugin")
        .await
        .assert_logged("Not logged message");
}

#[tokio::test]
#[should_panic(expected = "expected stdout to have \"Hello stderr world!\"")]
async fn assert_logged_fails_when_the_text_is_in_the_other_stream() {
    with_console();

    TestCommand::run("plugin")
        .await
        .stdout()
        .assert_logged("Hello stderr world!");
}

#[tokio::test]
#[should_panic(expected = "expected stderr not to have \"Hello stderr world!\"")]
async fn assert_not_logged_fails_with_the_text() {
    with_console();

    TestCommand::run("plugin")
        .await
        .stderr()
        .assert_not_logged("Hello stderr world!");
}

#[tokio::test]
#[should_panic(expected = "expected stdout to match \"Hello stderr world!\"")]
async fn assert_log_matches_fails_without_a_match() {
    with_console();

    TestCommand::run("plugin")
        .await
        .stdout()
        .assert_log_matches("Hello stderr world!");
}

#[tokio::test]
#[should_panic(expected = "expected stdout not to match \"Hello stdout world!\"")]
async fn assert_log_not_matches_fails_with_a_match() {
    with_console();

    TestCommand::run("plugin")
        .await
        .stdout()
        .assert_log_not_matches("Hello stdout world!");
}

#[test]
#[should_panic(expected = "expected the exit code 0, but it was 1. stderr is:\nException: Boom")]
fn assert_succeeded_shows_the_errors() {
    TestOutput::new(CommandOutput {
        stderr: "Exception: Boom".to_string(),
        exit_code: Some(1),
        ..CommandOutput::default()
    })
    .assert_succeeded();
}

#[test]
fn a_command_stopped_by_a_signal_failed() {
    let stopped = TestOutput::new(CommandOutput::default());
    let succeeded = std::panic::catch_unwind(|| stopped.assert_succeeded());

    stopped.assert_failed();
    assert!(succeeded.is_err());
}
