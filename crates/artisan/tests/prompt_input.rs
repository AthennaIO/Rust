//! The questions of `self.prompt` without a terminal: each one reads a line of the standard
//! input. The test runs this binary again as a child, with the lines in its input.

use std::io::Write;
use std::process::Stdio;

use athenna_artisan::prelude::*;
use athenna_artisan::{ArtisanError, Choice};
use athenna_common::prelude::*;
use pretty_assertions::assert_eq;

/// Ask one question of each kind.
#[command("ask:all")]
struct AskAll;

impl Command for AskAll {
    async fn handle(&mut self) -> Result<()> {
        let name = self
            .prompt
            .input("What is your name?")
            .default("Ana")
            .await?;
        let password = self.prompt.secret("Choose a password").await?;
        let admin = self.prompt.confirm("Is it an admin?").await?;
        let card = self
            .prompt
            .list(
                "Select the card",
                [
                    Choice::new("Debit card").value("debit").short("Debit"),
                    Choice::new("Credit card").value("credit").short("Credit"),
                ],
            )
            .await?;
        let roles = self
            .prompt
            .checkbox("Select the roles", ["customer", "admin", "editor"])
            .await?;
        let bio = self.prompt.editor("Write the bio").await?;

        self.logger.info(format!(
            "{name}|{}|{admin}|{card}|{}|{bio}",
            password.expose().len(),
            roles.join(",")
        ));

        Ok(())
    }
}

/// Ask a question that needs an answer.
#[command("ask:required")]
struct AskRequired;

impl Command for AskRequired {
    async fn handle(&mut self) -> Result<()> {
        let name = self
            .prompt
            .input("What is your name?")
            .validate(|name| match name.len() >= 3 {
                true => Ok(()),
                false => Err("Use 3 characters or more"),
            })
            .await?;

        self.logger.info(name);

        Ok(())
    }
}

/// End as Ctrl+C in a question ends.
#[command("ask:cancel")]
struct AskCancel;

impl Command for AskCancel {
    async fn handle(&mut self) -> Result<()> {
        Err(ArtisanError::PromptCancelled {
            question: "What is your name?".to_string(),
        })?
    }
}

/// Ask with the options of the questions.
#[command("ask:options")]
struct AskOptions;

impl Command for AskOptions {
    async fn handle(&mut self) -> Result<()> {
        let name = self
            .prompt
            .input("What is your ({yellow} name)?")
            .prefix("❯")
            .suffix(" (required)")
            .transformer(|name| name.to_uppercase())
            .await?;
        let card = self
            .prompt
            .list("Select the card", ["debit", "credit"])
            .default("credit")
            .await?;
        let checked = self
            .prompt
            .checkbox(
                "Select the roles",
                [Choice::new("customer").checked(), Choice::new("admin")],
            )
            .await?;
        let defaults = self
            .prompt
            .checkbox("Select the tags", ["a", "b", "c"])
            .default(["c", "a"])
            .await?;
        let workers = self.prompt.list("Workers?", ["1", "2", "4", "8"]).await?;
        let ordered = self
            .prompt
            .checkbox("Select the days", ["mon", "tue", "wed"])
            .await?;

        self.logger.info(format!(
            "{name}|{card}|{}|{}|{workers}|{}",
            checked.join(","),
            defaults.join(","),
            ordered.join(",")
        ));

        Ok(())
    }
}

/// Stop waiting for an answer that never comes.
#[command("ask:timeout")]
struct AskTimeout;

impl Command for AskTimeout {
    async fn handle(&mut self) -> Result<()> {
        let answer = tokio::time::timeout(
            std::time::Duration::from_millis(200),
            self.prompt.input("Never answered"),
        )
        .await;

        self.logger.info(format!("timed out: {}", answer.is_err()));

        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Card {
    Debit,
    Credit,
    Pix,
}

/// Ask for choices whose values are an enum.
#[command("ask:enum")]
struct AskEnum;

impl Command for AskEnum {
    async fn handle(&mut self) -> Result<()> {
        let cards = || {
            [
                Choice::new("Debit card").value(Card::Debit).short("Debit"),
                Choice::new("Credit card").value(Card::Credit),
                Choice::new("Pix").value(Card::Pix),
            ]
        };
        let card = self
            .prompt
            .list("Select the card", cards())
            .default(Card::Credit)
            .await?;
        let other = self.prompt.list("Select another card", cards()).await?;
        let many = self.prompt.checkbox("Select the cards", cards()).await?;
        let workers = self
            .prompt
            .list(
                "Workers?",
                [Choice::new("Four").value(4), Choice::new("One").value(1)],
            )
            .await?;

        self.logger
            .info(format!("{card:?}|{other:?}|{many:?}|{workers}"));

        Ok(())
    }
}

const CHILD: &str = "ARTISAN_PROMPT_CHILD";

/// Runs only as the child of the tests below.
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

/// The exit code, `stdout` and `stderr` of a command that reads `input`.
fn run(command: &str, input: &str) -> (String, String, String) {
    run_with(command, input.as_bytes(), false)
}

/// The same, with bytes, and with the input left open when `open`.
#[allow(clippy::unwrap_used)]
fn run_with(command: &str, input: &[u8], open: bool) -> (String, String, String) {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["child", "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, command)
        .env("NO_COLOR", "1")
        .env("LOG_PRETTY", "false")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();

    stdin.write_all(input).unwrap();

    let kept = open.then_some(stdin);
    let output = child.wait_with_output().unwrap();

    drop(kept);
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
fn reads_a_line_for_each_question() {
    let (code, stdout, stderr) = run(
        "ask:all",
        "Lima\ns3cr3t-password\nyes\n2\nadmin, 3\nA bio\n",
    );

    assert_eq!((code.as_str(), stderr.as_str()), ("0", ""));
    assert_eq!(
        stdout,
        "? What is your name? Lima\n\
         ? Choose a password ********\n\
         ? Is it an admin? Yes\n\
         ? Select the card Credit\n\
         ? Select the roles admin, editor\n\
         ? Write the bio Received\n\
         [  info  ] Lima|15|true|credit|admin,editor|A bio\n"
    );
}

#[test]
fn an_empty_line_is_enter() {
    let (code, stdout, _) = run("ask:all", "\n\n\n\n\n\n");

    assert_eq!(code, "0");
    assert!(
        stdout.ends_with("[  info  ] Ana|0|true|debit||\n"),
        "{stdout}"
    );
}

#[test]
fn a_refused_answer_reads_the_next_line() {
    let (code, stdout, stderr) = run("ask:required", "Al\nLima\n");

    assert_eq!(code, "0");
    assert_eq!(stderr, ">> Use 3 characters or more\n");
    assert_eq!(stdout, "? What is your name? Lima\n[  info  ] Lima\n");
}

#[test]
fn without_a_line_nor_a_default_the_question_fails() {
    let (code, stdout, stderr) = run("ask:required", "");

    assert_eq!((code.as_str(), stdout.as_str()), ("1", ""));
    assert_eq!(
        stderr,
        "ArtisanError: the question `What is your name?` has no answer\n"
    );
}

#[test]
fn a_choice_that_does_not_exist_reads_the_next_line() {
    let (code, stdout, stderr) = run("ask:all", "\ns3cr3t\nn\npix\n1\n\n\n");

    assert_eq!(code, "0");
    assert_eq!(stderr, ">> The answer is not one of the choices\n");
    assert!(stdout.contains("? Select the card Debit\n"), "{stdout}");
    assert!(!stdout.contains("pix") && !stderr.contains("pix"));
}

#[test]
fn a_cancelled_question_exits_with_130_and_writes_nothing() {
    let (code, stdout, stderr) = run("ask:cancel", "");

    assert_eq!(
        (code.as_str(), stdout.as_str(), stderr.as_str()),
        ("130", "", "")
    );
}

#[test]
fn the_options_change_the_question_and_its_answer() {
    let (code, stdout, stderr) = run("ask:options", "Lima\n\n\n\n4\n3, 1, 1\n");

    assert_eq!((code.as_str(), stderr.as_str()), ("0", ""));
    assert_eq!(
        stdout,
        "❯ What is your name? (required) LIMA\n\
         ? Select the card credit\n\
         ? Select the roles customer\n\
         ? Select the tags a, c\n\
         ? Workers? 4\n\
         ? Select the days mon, wed\n\
         [  info  ] Lima|credit|customer|a,c|4|mon,wed\n"
    );
}

#[test]
fn an_input_that_is_not_text_fails_the_question() {
    let (code, stdout, stderr) = run_with("ask:required", b"\xff\xfe\n", false);

    assert_eq!((code.as_str(), stdout.as_str()), ("1", ""));
    assert_eq!(
        stderr,
        "ArtisanError: an error occurred while asking `What is your name?`\n"
    );
}

#[test]
fn a_question_that_nobody_waits_for_does_not_keep_the_program_running() {
    let (code, stdout, _) = run_with("ask:timeout", b"", true);

    assert_eq!(
        (code.as_str(), stdout.as_str()),
        ("0", "[  info  ] timed out: true\n")
    );
}

#[test]
fn a_choice_of_any_type_is_read_by_its_name_value_or_number() {
    let (code, stdout, stderr) = run("ask:enum", "\nPix\n3, Debit card\n1\n");

    assert_eq!((code.as_str(), stderr.as_str()), ("0", ""));
    assert_eq!(
        stdout,
        "? Select the card Credit card\n\
         ? Select another card Pix\n\
         ? Select the cards Debit, Pix\n\
         ? Workers? One\n\
         [  info  ] Credit|Pix|[Debit, Pix]|1\n"
    );
}
