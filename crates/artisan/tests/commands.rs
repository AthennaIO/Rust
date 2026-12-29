//! Reading the arguments and options of a command, and running it in the same process.

use std::sync::{Mutex, PoisonError};

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;
use athenna_ioc::prelude::*;
use pretty_assertions::assert_eq;

static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn seen() -> Vec<String> {
    std::mem::take(&mut *SEEN.lock().unwrap_or_else(PoisonError::into_inner))
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Enum)]
enum Level {
    #[default]
    Info,
    Debug,
}

#[service]
struct Greeter;

impl Greeter {
    fn greet(&self, name: &str) -> String {
        format!("Hello, {name}!")
    }
}

/// Greet somebody.
#[command("greet")]
struct Greet {
    /// Who to greet.
    #[argument]
    name: String,

    /// The title.
    #[argument(default = "friend")]
    title: String,

    /// Write it in capital letters.
    #[opt(short = 'l')]
    loud: bool,

    /// How many times.
    #[opt(short = 't', default = 1)]
    times: u8,

    /// The level.
    #[opt(default = "info")]
    level: Level,

    /// A nickname.
    #[opt]
    nickname: Option<String>,

    /// The tags.
    #[opt(name = "tag")]
    tags: Vec<String>,

    greeter: Inject<Greeter>,

    #[value("app.name")]
    app_name: String,
}

impl Command for Greet {
    async fn handle(&mut self) -> Result<()> {
        let text = self.greeter.greet(&self.name);
        let text = if self.loud { text.to_uppercase() } else { text };

        self.logger.info("greeting");
        SEEN.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!(
                "{text} {} x{} {:?} {:?} {:?} {}",
                self.title, self.times, self.level, self.nickname, self.tags, self.app_name
            ));

        Ok(())
    }
}

/// Copy files.
#[command("files:copy")]
struct Copy {
    /// Where to.
    #[argument]
    target: String,

    /// The files.
    #[argument]
    files: Vec<String>,

    /// A token, never shown.
    #[opt]
    token: Option<Secret<String>>,
}

impl Command for Copy {
    async fn handle(&mut self) -> Result<()> {
        SEEN.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!(
                "{} {:?} {}",
                self.target,
                self.files,
                self.token.is_some()
            ));

        Ok(())
    }
}

/// A command with a field named `logger`, which comes first.
#[command("own:logger")]
struct OwnLogger {
    logger: String,
}

impl Command for OwnLogger {
    async fn handle(&mut self) -> Result<()> {
        self.logger.push_str("mine");
        SEEN.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(self.logger.clone());

        Ok(())
    }
}

/// Fail on purpose.
#[command("fail")]
struct Fail;

impl Command for Fail {
    async fn handle(&mut self) -> Result<()> {
        Err(Exception::new("it failed").status(409))
    }
}

#[tokio::test]
async fn reads_the_arguments_and_the_options() {
    Artisan::call("greet Ana").await.unwrap();
    Artisan::call("greet Ana sir --loud -t 3 --level=debug --nickname Ana --tag a --tag b")
        .await
        .unwrap();

    assert_eq!(
        seen(),
        [
            r#"Hello, Ana! friend x1 Info None [] Athenna"#,
            r#"HELLO, ANA! sir x3 Debug Some("Ana") ["a", "b"] Athenna"#,
        ]
    );
}

#[tokio::test]
async fn keeps_spaces_inside_quotes() {
    Artisan::call(r#"greet "Ana Lima" 'dear friend'"#)
        .await
        .unwrap();

    assert_eq!(
        seen(),
        ["Hello, Ana Lima! dear friend x1 Info None [] Athenna"]
    );
}

#[tokio::test]
async fn reads_many_values_and_secrets() {
    Artisan::call("files:copy out a.txt b.txt --token s3cr3t")
        .await
        .unwrap();
    Artisan::call("files:copy out").await.unwrap();

    assert_eq!(seen(), [r#"out ["a.txt", "b.txt"] true"#, "out [] false"]);
}

#[tokio::test]
async fn a_field_of_the_command_comes_before_the_shared_logger() {
    Artisan::call("own:logger").await.unwrap();

    assert_eq!(seen(), ["mine"]);
}

#[tokio::test]
async fn gives_the_error_of_the_command() {
    let error = Artisan::call("fail").await.unwrap_err();

    assert_eq!(error.to_string(), "it failed");
    assert_eq!(error.status, 409);
}

#[tokio::test]
async fn never_repeats_a_typed_value_in_an_error() {
    let cases = [
        ("greet", "missing required argument `name`"),
        (
            "greet Ana -t many",
            "the option `--times` must be a whole number",
        ),
        (
            "greet Ana --level loud",
            "the option `--level` must be one of `info`, `debug`",
        ),
        (
            "greet Ana --password=hunter2",
            "unknown option `--password`",
        ),
        (
            "greet Ana sir hunter2",
            "too many arguments: `greet` takes 2 arguments",
        ),
        (
            "greet Ana --nickname",
            "the option `--nickname` needs a value",
        ),
        (
            "greet 'Ana",
            "the text of the command has a quote that is not closed",
        ),
        ("gret Ana", "unknown command `gret`"),
        ("--token s3cr3t files:copy out", "unknown option `--token`"),
        ("-t 3 greet Ana", "unknown option `-t`"),
        ("--token=s3cr3t files:copy out", "unknown option `--token`"),
        ("-ts3cr3t files:copy out", "unknown option `-t`"),
        ("files:copy out --tokn=s3cr3t", "unknown option `--tokn`"),
        ("files:copy out -xs3cr3t", "unknown option `-x`"),
        (
            "greet Ana --times=-5",
            "the option `--times` must be a whole number",
        ),
    ];

    for (text, expected) in cases {
        let error = Artisan::call(text).await.unwrap_err();

        assert_eq!(error.to_string(), expected, "{text}");
        assert!(!error.to_string().contains("hunter2") && !error.to_string().contains("s3cr3t"));
    }

    assert!(seen().is_empty());
}

#[test]
fn builds_the_command_with_its_defaults() {
    let mut greet = Greet::default();

    assert_eq!(greet.title, "friend");
    assert_eq!(greet.times, 1);
    assert_eq!(greet.level, Level::Info);
    assert_eq!(greet.app_name, "Athenna");
    assert_eq!(greet.greeter.greet("Ana"), "Hello, Ana!");

    greet.name = "Ana".to_string();
    greet.loud = true;

    assert!(greet.name == "Ana" && greet.loud);
}

#[test]
fn builds_the_command_with_its_fields() {
    let copy = Copy {
        target: "out".to_string(),
        files: vec![],
        token: None,
    };

    assert_eq!(copy.target, "out");
}

#[test]
fn lists_the_commands() {
    assert!(Artisan::has_command("greet"));
    assert!(Artisan::has_command("list"));
    assert!(!Artisan::has_command("nope"));

    let commands = Artisan::commands_info("").unwrap();
    let names: Vec<&String> = commands.keys().collect();

    assert_eq!(
        names,
        [
            "fail",
            "files:copy [options] <target> [files...]",
            "greet [options] <name> [title]",
            "key:generate [options]",
            "list <alias>",
            "own:logger",
        ]
    );
    assert_eq!(
        commands["greet [options] <name> [title]"],
        "Greet somebody."
    );

    let files = Artisan::commands_info("files").unwrap();

    assert_eq!(files.len(), 1);
}
