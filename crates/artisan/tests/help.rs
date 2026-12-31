//! The help, the version and the exit codes of `Artisan::parse()`.

use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};

use athenna_artisan::__private::run;
use athenna_artisan::prelude::*;
use athenna_common::prelude::*;
use pretty_assertions::assert_eq;

/// Greet somebody.
#[command("greet")]
struct Greet {
    /// Who to greet.
    #[argument]
    name: String,

    /// Write it in capital letters.
    #[opt(short = 'l')]
    loud: bool,

    /// The level.
    #[opt(default = "info")]
    level: String,
}

impl Command for Greet {
    async fn handle(&mut self) -> Result<()> {
        let _ = (&self.name, self.loud, &self.level);

        Ok(())
    }
}

/// Count the users.
#[command("count")]
struct Count {
    /// Show each user.
    #[opt(short = 'v')]
    verbose: bool,
}

/// What `count` received.
static VERBOSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl Command for Count {
    async fn handle(&mut self) -> Result<()> {
        VERBOSE.store(self.verbose, std::sync::atomic::Ordering::SeqCst);

        Ok(())
    }
}

/// Fail on purpose.
#[command("fail")]
struct Fail;

impl Command for Fail {
    async fn handle(&mut self) -> Result<()> {
        Err(Exception::new("it failed"))
    }
}

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Write for Buffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Write::write(
            &mut *self.0.lock().unwrap_or_else(PoisonError::into_inner),
            bytes,
        )
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Buffer {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap_or_else(PoisonError::into_inner)).to_string()
    }
}

async fn parse(arguments: &[&str]) -> (u8, String, String) {
    Color::set_enabled(false);
    athenna_config::Env::set("LOG_PRETTY", "false");

    let out = Buffer::default();
    let err = Buffer::default();
    let mut all = vec!["target/debug/app".to_string()];

    all.extend(arguments.iter().map(ToString::to_string));

    let code = run(
        all,
        Some("1.2.0".to_string()),
        None,
        Box::new(out.clone()),
        Box::new(err.clone()),
    )
    .await;

    (code, out.text(), err.text())
}

const GREET: &str = "\
Usage:
  app greet [options] <name>

Description:
  Greet somebody.

Arguments:
  name             Who to greet.

Options:
  -l, --loud       Write it in capital letters.
  --level <level>  The level. (default: \"info\")

Global Options:
  --env <env>      The environment the command should run under.
  -h, --help       Display help for command
";

#[tokio::test]
async fn shows_the_help_of_a_command() {
    for arguments in [
        &["greet", "--help"][..],
        &["greet", "-h"],
        &["help", "greet"],
        &["-h", "greet"],
    ] {
        assert_eq!(
            parse(arguments).await,
            (0, GREET.to_string(), String::new()),
            "{arguments:?}"
        );
    }
}

#[tokio::test]
async fn shows_the_help_of_the_program() {
    let (code, out, err) = parse(&["--help"]).await;

    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        out,
        "\
Usage:
  app [command] [arguments] [options]

Available Commands:
  count [options]         Count the users.
  fail                    Fail on purpose.
  greet [options] <name>  Greet somebody.
  help [command]          Display help for [command]
  key:generate [options]  Set the application key.
  list <alias>            List all commands available of the alias.

Options:
  --env <env>             The environment the command should run under.
  -v, --version           Output the application version.
  -h, --help              Display help for command
"
    );
}

#[tokio::test]
async fn without_a_command_shows_the_help_as_an_error() {
    let (code, out, err) = parse(&[]).await;

    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.starts_with("Usage:\n  app [command]"));
}

#[tokio::test]
async fn shows_the_version() {
    assert_eq!(
        parse(&["-v"]).await,
        (0, "1.2.0\n".to_string(), String::new())
    );
    assert_eq!(parse(&["--version"]).await.1, "1.2.0\n");
    assert_eq!(parse(&["--env", "local", "-v"]).await.1, "1.2.0\n");
    assert_eq!(parse(&["-v", "greet", "Ana"]).await.1, "1.2.0\n");
    assert_eq!(
        parse(&["--env", "local", "-v", "greet", "Ana"]).await.1,
        "1.2.0\n"
    );
    assert_eq!(parse(&["greet", "Ana", "--version"]).await.1, "1.2.0\n");
}

#[tokio::test]
async fn a_command_may_take_v_after_its_name() {
    let (code, out, _) = parse(&["count", "-v"]).await;

    assert_eq!(code, 0);
    assert_ne!(out, "1.2.0\n");
    assert!(VERBOSE.load(std::sync::atomic::Ordering::SeqCst));

    // Before the name, after a command without a `-v` of its own, and `--version`: the version.
    assert_eq!(parse(&["-v", "count"]).await.1, "1.2.0\n");
    assert_eq!(parse(&["greet", "Ana", "-v"]).await.1, "1.2.0\n");
    assert_eq!(parse(&["count", "--version"]).await.1, "1.2.0\n");
}

#[tokio::test]
async fn before_the_command_only_the_options_of_the_program_count() {
    let (code, out, err) = parse(&["--token", "s3cr3t", "greet", "Ana"]).await;

    assert_eq!((code, out.as_str()), (1, ""));
    assert_eq!(err, "error: unknown option `--token`\n");
}

#[tokio::test]
async fn a_mistake_shows_the_error_and_the_help() {
    let (code, out, err) = parse(&["greet"]).await;

    assert_eq!((code, out.as_str()), (1, ""));
    assert_eq!(
        err,
        format!("error: missing required argument `name`\n\n{GREET}")
    );
}

#[tokio::test]
async fn an_unknown_command_suggests_the_closest_one() {
    let (code, _, err) = parse(&["gret"]).await;

    assert_eq!(code, 1);
    assert_eq!(
        err,
        "error: unknown command `gret`\n(Did you mean `greet`?)\n"
    );
}

#[tokio::test]
async fn the_exit_code_follows_the_command() {
    assert_eq!(
        parse(&["greet", "Ana"]).await,
        (0, String::new(), String::new())
    );

    // The error goes to the logger, and the test of the logger reads it.
    let (code, out, err) = parse(&["fail"]).await;

    assert_eq!((code, out.as_str(), err.as_str()), (1, "", ""));
}

#[tokio::test]
async fn the_display_name_goes_above_the_help_of_the_program() {
    Color::set_enabled(false);

    let out = Buffer::default();
    let code = run(
        vec!["app".to_string(), "--help".to_string()],
        None,
        Some("Hi".to_string()),
        Box::new(out.clone()),
        Box::new(std::io::sink()),
    )
    .await;

    assert_eq!(code, 0);
    assert!(out.text().starts_with(
        "  _   _ _ \n | | | (_)\n | |_| | |\n |  _  | |\n |_| |_|_|\n          \nUsage:\n"
    ));
}

#[tokio::test]
async fn the_display_name_goes_only_on_the_help_of_the_program() {
    Color::set_enabled(false);

    let banner = "  _   _ _ \n | | | (_)\n | |_| | |\n |  _  | |\n |_| |_|_|\n          \nUsage:\n";
    let run_with = async |arguments: &[&str]| {
        let (out, err) = (Buffer::default(), Buffer::default());
        let code = run(
            arguments.iter().map(ToString::to_string).collect(),
            None,
            Some("Hi".to_string()),
            Box::new(out.clone()),
            Box::new(err.clone()),
        )
        .await;

        (code, out.text(), err.text())
    };

    let (code, out, err) = run_with(&["app"]).await;

    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.starts_with(banner));

    let (code, out, err) = run_with(&["app", "greet", "--help"]).await;

    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.starts_with("Usage:\n  app greet"), "{out}");
}
