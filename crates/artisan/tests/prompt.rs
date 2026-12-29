//! The questions of `self.prompt`, answered by the fake.
#![cfg(feature = "testing")]

use std::sync::{Mutex, PoisonError};

use athenna_artisan::prelude::*;
use athenna_artisan::{Choice, CommandLogger, CommandPrompt, Context};
use athenna_common::prelude::*;
use pretty_assertions::assert_eq;

/// What the last run of `user:create` read.
static READ: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Create a user.
#[command("user:create")]
struct CreateUser {
    /// The shortest name.
    #[opt(default = "2")]
    min: usize,
}

impl Command for CreateUser {
    async fn handle(&mut self) -> Result<()> {
        let name = self
            .prompt
            .input("What is the ({yellow} name)?")
            .filter(|name| name.trim().to_string())
            .validate(|name| match name.chars().count() >= self.min {
                true => Ok(()),
                false => Err(format!("Use {} characters or more", self.min)),
            })
            .await?;
        let password = self.prompt.secret("Choose a password").await?;
        let admin = self
            .prompt
            .confirm("Is it an admin?")
            .default(false)
            .await?;
        let bio = self.prompt.editor("Write the bio").default("Hello").await?;
        let card = self
            .prompt
            .list(
                "Select the card",
                [
                    Choice::new("Debit card").value("debit"),
                    Choice::new("Credit card").value("credit"),
                ],
            )
            .await?;
        let roles = self
            .prompt
            .checkbox("Select the roles", ["customer", "admin", "editor"])
            .await?;

        assert_eq!(format!("{password:?}"), "***");

        *READ.lock().unwrap_or_else(PoisonError::into_inner) = vec![
            name,
            password.expose().clone(),
            admin.to_string(),
            bio,
            card.to_string(),
            roles.join(","),
        ];

        Ok(())
    }
}

fn read() -> Vec<String> {
    READ.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

#[tokio::test]
async fn answers_each_kind_of_question() {
    let prompt = CommandPrompt::fake()
        .answer("What is the name?", "  Ana  ")
        .answer("Choose a password", "s3cr3t-password")
        .answer("Is it an admin?", true)
        .answer("Write the bio", "I write Rust")
        .answer("Select the card", "Credit card")
        .answer("Select the roles", ["admin", "editor"]);

    Artisan::call("user:create").await.unwrap();

    assert_eq!(
        read(),
        [
            "Ana",
            "s3cr3t-password",
            "true",
            "I write Rust",
            "credit",
            "admin,editor"
        ]
    );
    prompt.assert_asked("What is the name?");
    prompt.assert_asked("Select the roles");
    prompt.assert_not_asked("Delete everything?");
}

#[tokio::test]
async fn a_question_without_an_answer_takes_its_default_or_fails() {
    let _prompt = CommandPrompt::fake()
        .answer("What is the name?", "Ana")
        .answer("Choose a password", "s3cr3t-password")
        .answer("Select the card", "debit")
        .answer("Select the roles", Vec::<String>::new());

    Artisan::call("user:create").await.unwrap();

    // `Is it an admin?` and `Write the bio` took their defaults.
    assert_eq!(
        read(),
        ["Ana", "s3cr3t-password", "false", "Hello", "debit", ""]
    );

    let _prompt = CommandPrompt::fake().answer("What is the name?", "Ana");
    let error = Artisan::call("user:create").await.unwrap_err();

    assert_eq!(error.code, "E_NO_ANSWER");
    assert_eq!(
        error.message,
        "the question `Choose a password` has no answer"
    );
}

#[tokio::test]
async fn validate_reads_the_command_and_never_repeats_the_answer() {
    let _prompt = CommandPrompt::fake().answer("What is the name?", "  Al  ");
    let error = Artisan::call("user:create --min 3").await.unwrap_err();

    assert_eq!(error.code, "E_INVALID_ANSWER");
    assert_eq!(
        error.message,
        "the answer to `What is the name?` was refused: Use 3 characters or more"
    );
    assert!(!format!("{error:?}").contains("Al"));
}

#[tokio::test]
async fn an_answer_that_does_not_fit_fails() {
    let _prompt = CommandPrompt::fake()
        .answer("What is the name?", "Ana")
        .answer("Choose a password", "s3cr3t-password")
        .answer("Is it an admin?", "yes");
    let error = Artisan::call("user:create").await.unwrap_err();

    assert_eq!(error.code, "E_INVALID_ANSWER");
    assert!(error.message.contains("`Is it an admin?`"));
    assert!(!format!("{error:?}").contains("s3cr3t"));

    let _prompt = CommandPrompt::fake()
        .answer("What is the name?", "Ana")
        .answer("Choose a password", "s3cr3t-password")
        .answer("Select the card", "pix");
    let error = Artisan::call("user:create").await.unwrap_err();

    assert_eq!(error.code, "E_INVALID_ANSWER");
    assert!(error.message.contains("`Select the card`"));
}

/// Ask until the answer is no, as a command that adds properties.
#[command("make:crud")]
struct MakeCrud;

impl Command for MakeCrud {
    async fn handle(&mut self) -> Result<()> {
        let mut names = Vec::new();

        while self.prompt.confirm("Add another property?").await? {
            names.push(self.prompt.input("What is its name?").await?);
        }

        let skipped = self
            .prompt
            .input("Never asked")
            .default("the default")
            .when(names.is_empty())
            .await?;
        let empty = self.prompt.input("Never asked").when(false).await?;

        names.push(skipped);
        names.push(empty);
        *READ.lock().unwrap_or_else(PoisonError::into_inner) = names;

        Ok(())
    }
}

#[tokio::test]
async fn the_same_question_takes_its_answers_in_order() {
    let prompt = CommandPrompt::fake()
        .answer("Add another property?", true)
        .answer("What is its name?", "id")
        .answer("Add another property?", true)
        .answer("What is its name?", "name")
        .answer("Add another property?", false);

    Artisan::call("make:crud").await.unwrap();

    // `when(false)` gives the default, or an empty answer.
    assert_eq!(read(), ["id", "name", "the default", ""]);
    prompt.assert_not_asked("Never asked");
}

#[tokio::test]
async fn when_true_asks() {
    let prompt = CommandPrompt::fake().answer("Add another property?", false);

    Artisan::call("make:crud").await.unwrap();

    assert_eq!(read(), ["the default", ""]);
    prompt.assert_asked("Never asked");
}

/// A command with a field of its own named `prompt`.
#[command("own:prompt")]
struct OwnPrompt {
    #[value("app.name")]
    prompt: String,
}

impl Command for OwnPrompt {
    async fn handle(&mut self) -> Result<()> {
        *READ.lock().unwrap_or_else(PoisonError::into_inner) = vec![self.prompt.clone()];

        Ok(())
    }
}

#[tokio::test]
async fn a_field_named_prompt_comes_first() {
    athenna_config::Config::set("app.name", "Acme").unwrap();

    Artisan::call("own:prompt").await.unwrap();

    assert_eq!(read(), ["Acme"]);
}

#[tokio::test]
async fn the_fake_writes_nothing() {
    let logger = CommandLogger::fake();
    let _prompt = CommandPrompt::fake().answer("What is your name?", "Ana");

    let name = Context::shared()
        .prompt
        .input("What is your name?")
        .await
        .unwrap();

    assert_eq!(name, "Ana");
    assert_eq!(logger.output(), "");
}

#[test]
#[should_panic(expected = "expected the question \"Bye?\" to be asked")]
fn assert_asked_fails_without_the_question() {
    let prompt = CommandPrompt::fake().answer("Bye?", "s3cr3t");

    prompt.assert_asked("Bye?");
}

#[test]
fn a_failed_assert_never_shows_an_answer() {
    let result = std::panic::catch_unwind(|| {
        CommandPrompt::fake()
            .answer("Hi?", "s3cr3t")
            .assert_asked("Hi?");
    });
    let message = result.unwrap_err();
    let message = message.downcast_ref::<String>().unwrap();

    assert!(!message.contains("s3cr3t"), "{message}");
}

#[tokio::test]
async fn the_choices_come_in_their_order_and_once() {
    let _prompt = CommandPrompt::fake().answer("Select the days", ["wed", "mon", "wed"]);

    let days = Context::shared()
        .prompt
        .checkbox("Select the days", ["mon", "tue", "wed"])
        .await
        .unwrap();

    assert_eq!(days, ["mon", "wed"]);
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Card {
    Debit,
    Credit,
    Pix,
}

fn cards() -> [Choice<Card>; 3] {
    [
        Choice::new("Debit card").value(Card::Debit),
        Choice::new("Credit card").value(Card::Credit),
        Choice::new("Pix").value(Card::Pix),
    ]
}

#[tokio::test]
async fn a_choice_gives_a_value_of_any_type() {
    let _prompt = CommandPrompt::fake()
        .answer("Select the card", "Credit card")
        .answer("Select the cards", ["Pix", "Debit card"]);
    let prompt = &Context::shared().prompt;

    let card = prompt
        .list("Select the card", cards())
        .validate(|card| match card {
            Card::Pix => Err("Pix is not accepted"),
            _ => Ok(()),
        })
        .await
        .unwrap();
    let many = prompt.checkbox("Select the cards", cards()).await.unwrap();
    let default = prompt
        .list("Select the default card", cards())
        .default(Card::Pix)
        .await
        .unwrap();

    assert_eq!(card, Card::Credit);
    assert_eq!(many, [Card::Debit, Card::Pix]);
    assert_eq!(default, Card::Pix);
}

#[tokio::test]
async fn validate_reads_the_value_of_the_choice() {
    let _prompt = CommandPrompt::fake().answer("Select the card", "Pix");

    let error = Context::shared()
        .prompt
        .list("Select the card", cards())
        .validate(|card| match card {
            Card::Pix => Err("Pix is not accepted"),
            _ => Ok(()),
        })
        .await
        .unwrap_err();

    assert_eq!(
        error.message,
        "the answer to `Select the card` was refused: Pix is not accepted"
    );
}

#[tokio::test]
async fn a_skipped_list_takes_its_default_or_fails() {
    let prompt = &Context::shared().prompt;

    let skipped = prompt
        .list("Select the card", cards())
        .default(Card::Credit)
        .when(false)
        .await
        .unwrap();
    let error = prompt
        .list("Select the card", cards())
        .when(false)
        .await
        .unwrap_err();

    assert_eq!(skipped, Card::Credit);
    assert_eq!(error.code, "E_NO_ANSWER");
}

#[tokio::test]
async fn the_default_of_a_checkbox_keeps_the_checked_choices() {
    let _prompt = CommandPrompt::fake();

    let roles = Context::shared()
        .prompt
        .checkbox(
            "Select the roles",
            [
                Choice::new("customer").checked(),
                Choice::new("admin"),
                Choice::new("editor"),
            ],
        )
        .default(["editor", "nobody"])
        .await
        .unwrap();

    assert_eq!(roles, ["customer", "editor"]);
}

#[tokio::test]
async fn a_default_is_found_by_its_value() {
    let _prompt = CommandPrompt::fake().answer("How many workers?", "4");
    let prompt = &Context::shared().prompt;
    let saved = String::from("pix");

    let card = prompt
        .list(
            "Select the card",
            [
                Choice::new("Debit card").value("debit"),
                Choice::new("Pix").value("pix"),
            ],
        )
        .default(saved)
        .await
        .unwrap();
    let workers = prompt
        .list(
            "How many workers?",
            [Choice::new("Four").value(4), Choice::new("One").value(1)],
        )
        .await
        .unwrap();

    assert_eq!((card, workers), ("pix", 4));
}
