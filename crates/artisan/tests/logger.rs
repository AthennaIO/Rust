//! What `self.logger` and the errors of the commands write, and where. The test runs this
//! binary again as a child, so it reads the real terminal streams, as the Node.js version
//! wrote them.

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;
use pretty_assertions::assert_eq;
use serde_json::json;

/// Write one line of each kind.
#[command("log:all")]
struct LogAll;

impl Command for LogAll {
    async fn handle(&mut self) -> Result<()> {
        self.logger.simple("({bold,green} [ MAKING COMMAND ])\n");
        self.logger
            .simple(format!("Hello {} and ({{yellow}} yellow) end", "world"));
        self.logger
            .success("Command ({yellow} \"X\") successfully created.");
        self.logger.info("info message");
        self.logger.error("error message");
        self.logger
            .action("create")
            .succeeded("app/Services/Service.ts");
        self.logger
            .column(json!({ "make:command <name>": "Make a new command file." }))
            .columns(["COMMAND", "DESCRIPTION"])
            .render();

        Ok(())
    }
}

/// Fail with the code that shows only the message.
#[command("fail:simple")]
struct FailSimple;

impl Command for FailSimple {
    async fn handle(&mut self) -> Result<()> {
        Err(Exception::new("The file ({yellow} \"x.ts\") already exists.").code("E_SIMPLE_CLI"))
    }
}

/// Fail with an exception.
#[command("fail:exception")]
struct FailException;

impl Command for FailException {
    async fn handle(&mut self) -> Result<()> {
        Err(Exception::new("My exception message").help("Some help"))
    }
}

/// An error of the project, that is not an exception.
#[derive(Debug, Error)]
#[error("Plain error message")]
struct PlainError;

/// Fail with an error that is not an exception.
#[command("fail:plain")]
struct FailPlain;

impl Command for FailPlain {
    async fn handle(&mut self) -> Result<()> {
        Err(PlainError)?
    }
}

/// Fail with an error of the standard library.
#[command("fail:io")]
struct FailIo;

impl Command for FailIo {
    async fn handle(&mut self) -> Result<()> {
        Err(std::io::Error::other("No space left on the disk"))?
    }
}

const CHILD: &str = "ARTISAN_LOGGER_CHILD";

/// Runs only as the child of the tests below: the markers leave out what the test harness
/// writes.
#[tokio::test]
async fn child() {
    let Ok(command) = std::env::var(CHILD) else {
        return;
    };

    println!("\n<<<");
    eprintln!("\n<<<");

    let arguments = vec!["app".to_string(), command];
    let code = athenna_artisan::__private::run(
        arguments,
        None,
        None,
        Box::new(std::io::sink()),
        Box::new(std::io::sink()),
    )
    .await;

    println!(">>> {code}");
    eprintln!(">>>");
}

/// The exit code, `stdout` and `stderr` of a command, run in a child.
fn run(command: &str) -> (String, String, String) {
    run_with(command, "false")
}

#[allow(clippy::unwrap_used)]
fn run_with(command: &str, pretty: &str) -> (String, String, String) {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["child", "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, command)
        .env("NO_COLOR", "1")
        .env("LOG_PRETTY", pretty)
        .output()
        .unwrap();
    let between = |bytes: &[u8]| -> String {
        let text = String::from_utf8_lossy(bytes);
        let start = text.find("<<<\n").unwrap() + 4;
        let end = text.rfind(">>>").unwrap();

        text[start..end].to_string()
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let code = stdout[stdout.rfind(">>> ").unwrap() + 4..]
        .lines()
        .next()
        .unwrap()
        .to_string();

    (code, between(&output.stdout), between(&output.stderr))
}

#[test]
fn writes_like_the_console_of_node() {
    let (code, stdout, stderr) = run("log:all");

    assert_eq!(code, "0");
    assert_eq!(
        stdout,
        "[ MAKING COMMAND ]\n\
         \n\
         Hello world and yellow end\n\
         [  success  ] Command \"X\" successfully created.\n\
         [  info  ] info message\n\
         CREATE: app/Services/Service.ts\n\
         COMMAND             DESCRIPTION\n\
         make:command <name> Make a new command file.\n"
    );
    assert_eq!(stderr, "[  error  ] error message\n");
}

#[test]
fn the_code_e_simple_cli_shows_only_the_message() {
    let (code, stdout, stderr) = run("fail:simple");

    assert_eq!((code.as_str(), stdout.as_str()), ("1", ""));
    assert_eq!(stderr, "[  error  ] The file \"x.ts\" already exists.\n");
}

#[test]
fn an_error_shows_its_name_and_its_message() {
    let (code, stdout, stderr) = run("fail:exception");

    assert_eq!((code.as_str(), stdout.as_str()), ("1", ""));
    assert_eq!(stderr, "Exception: My exception message\n");
}

#[test]
fn with_log_pretty_an_error_shows_its_help_and_where_it_happened() {
    let (code, stdout, stderr) = run_with("fail:exception", "true");

    assert_eq!((code.as_str(), stdout.as_str()), ("1", ""));
    assert!(stderr.contains("My exception message"));
    assert!(stderr.contains("Some help"));
    assert!(stderr.contains("tests/logger.rs"));
}

#[test]
fn an_error_of_rust_shows_the_name_of_its_type() {
    let (code, stdout, stderr) = run("fail:plain");

    assert_eq!((code.as_str(), stdout.as_str()), ("1", ""));
    assert_eq!(stderr, "PlainError: Plain error message\n");

    let (code, _, stderr) = run("fail:io");

    assert_eq!(code, "1");
    assert_eq!(stderr, "Error: No space left on the disk\n");
}
