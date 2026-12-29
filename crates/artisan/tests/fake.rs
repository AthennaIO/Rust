//! The fake of `self.logger`, and what the spinners and the tasks write out of a terminal.
#![cfg(feature = "testing")]

use athenna_artisan::prelude::*;
use athenna_artisan::{CommandLogger, Context, TaskStatus};
use athenna_common::prelude::*;
use pretty_assertions::assert_eq;

/// Seed the users.
#[command("db:seed")]
struct Seed {
    /// The connection.
    #[opt(default = "postgres")]
    connection: String,
}

impl Command for Seed {
    async fn handle(&mut self) -> Result<()> {
        self.logger.simple("({bold,green} [ SEEDING DATABASE ])\n");

        self.logger
            .task()
            .add("Seed the users", async |task| {
                task.message(format!("with {}", self.connection)).complete();
                Ok(())
            })
            .add_promise("Seed the posts", async || Ok(()))
            .run()
            .await?;

        self.logger.success(format!(
            "Database ({{yellow}} \"{}\") seeded.",
            self.connection
        ));

        Ok(())
    }
}

#[tokio::test]
async fn keeps_what_a_command_writes() {
    let logger = CommandLogger::fake();

    Artisan::call("db:seed --connection mysql").await.unwrap();

    logger.stdout().assert_logged("[ SEEDING DATABASE ]");
    logger
        .stdout()
        .assert_logged("[  success  ] Database \"mysql\" seeded.");
    logger
        .stderr()
        .assert_log_matches(r"→ Seed the users \d+ms\n  with mysql");
    logger
        .stderr()
        .assert_log_matches(r"→ Seed the posts \d+ms");
    logger.stdout().assert_not_logged("Seed the users");
    logger.assert_log_not_matches(r"\[  error  \]");
}

#[tokio::test]
async fn the_steps_after_a_failed_one_do_not_run() {
    let logger = CommandLogger::fake();
    let result = Context::shared()
        .logger
        .task()
        .add("First", async |task| {
            task.complete();
            Ok(())
        })
        .add("Second", async |task| {
            task.message("it broke").fail();
            Ok(())
        })
        .add("Third", async |_task| -> Result<()> { unreachable!() })
        .run()
        .await;

    assert!(result.is_ok());
    logger.assert_log_matches(r"(?m)^- First\n→ Second\n→ Third\n→ First \d+ms$");
    logger.assert_log_matches(r"→ Second \d+ms \n  it broke\n→ Third");
}

#[tokio::test]
async fn an_error_of_a_step_fails_it_and_stops_the_task() {
    let logger = CommandLogger::fake();
    let error = Context::shared()
        .logger
        .task()
        .add_promise("Compile", async || {
            Err(Exception::new("the code has an error"))
        })
        .add_promise("Never", async || Ok(()))
        .run()
        .await
        .unwrap_err();

    assert_eq!(error.message, "the code has an error");
    logger.assert_log_matches(r"→ Compile \d+ms \n  the code has an error\n→ Never");
}

#[tokio::test]
async fn a_step_must_complete_or_fail() {
    let _logger = CommandLogger::fake();

    let status = std::sync::Mutex::new(TaskStatus::Idle);
    let error = Context::shared()
        .logger
        .task()
        .add("Forgotten", async |task| {
            *status.lock().unwrap() = task.status();
            Ok(())
        })
        .run()
        .await
        .unwrap_err();

    assert_eq!(*status.lock().unwrap(), TaskStatus::Running);
    assert_eq!(error.code, "E_RUNNING_TASK");
    assert_eq!(
        error.message,
        "the task `Forgotten` ended while it was still running"
    );
}

#[tokio::test]
async fn a_spinner_out_of_a_terminal_writes_its_start_and_its_end() {
    let logger = CommandLogger::fake();
    let spinner = Context::shared().logger.spinner("Loading");

    spinner.start();
    spinner.text("Loaded").succeed();
    Context::shared().logger.spinner("Again").start().fail();

    let count = Context::shared()
        .logger
        .promise_spinner(async { Ok::<_, Exception>(7) })
        .text("Counting")
        .await
        .unwrap();
    let error = Context::shared()
        .logger
        .promise_spinner(async { Err::<(), _>(Exception::new("no")) })
        .text("Bad")
        .fail_text("Bad failed")
        .await;

    assert_eq!(count, 7);
    assert!(error.is_err());
    assert_eq!(
        logger.stderr().output(),
        "- Loading\n✔ Loaded\n- Again\n✖ Again\n- Counting\n✔ Counting\n- Bad\n✖ Bad failed"
    );
    assert_eq!(logger.stdout().output(), "");
}

#[test]
fn update_out_of_a_terminal_writes_each_text() {
    let logger = CommandLogger::fake();

    Context::shared().logger.update("one");
    Context::shared().logger.update("two");

    assert_eq!(logger.output(), "one\ntwo");
}

#[test]
fn writes_big_letters() {
    let logger = CommandLogger::fake();

    Context::shared().logger.rainbow("Hi");

    assert_eq!(
        logger.output(),
        "  _   _ _ \n | | | (_)\n | |_| | |\n |  _  | |\n |_| |_|_|\n          \n"
    );
}

#[test]
#[should_panic(expected = "expected the logs to have \"Bye\"")]
fn fails_the_test_when_the_text_is_not_there() {
    let logger = CommandLogger::fake();

    Context::shared().logger.info("Hi");

    logger.assert_logged("Bye");
}

#[tokio::test]
async fn list_writes_the_commands_of_a_group() {
    let logger = CommandLogger::fake();

    Artisan::call("list db").await.unwrap();

    assert_eq!(
        logger.output(),
        "[ LISTING DB ]\n\nCOMMAND           DESCRIPTION\ndb:seed [options] Seed the users."
    );
}

#[test]
fn writes_actions_in_one_column() {
    let logger = CommandLogger::fake();
    let create = Context::shared().logger.action("create");
    let up = Context::shared().logger.action("up");

    create.succeeded("app/a.ts");
    create.reason("already exists").skipped("app/b.ts");
    create.reason("no permission").failed("app/c.ts");
    create.failed("app/d.ts");
    up.succeeded("x");
    up.skipped("y");

    assert_eq!(
        logger.output(),
        "CREATE: app/a.ts\n\
         SKIP:   app/b.ts (already exists)\n\
         ERROR:  app/c.ts (no permission)\n\
         ERROR:  app/d.ts\n\
         UP:    x\n\
         SKIP:  y"
    );
}

#[tokio::test]
async fn list_of_a_group_without_commands_writes_only_the_titles() {
    let logger = CommandLogger::fake();

    Artisan::call("list nope").await.unwrap();

    assert_eq!(logger.output(), "[ LISTING NOPE ]\n\nCOMMAND DESCRIPTION");
}
