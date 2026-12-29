//! Commands written as a function, with `Artisan::route()`.
#![cfg(feature = "testing")]
#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};

use athenna_artisan::__private::run;
use athenna_artisan::prelude::*;
use athenna_artisan::{CommandLogger, CommandPrompt, RouteCommand};
use athenna_common::prelude::*;
use pretty_assertions::assert_eq;

static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn see(text: String) {
    SEEN.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(text);
}

fn seen() -> Vec<String> {
    std::mem::take(&mut *SEEN.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The routes of these tests, written once, before the first call, as `main` does.
fn routes() {
    static WRITTEN: std::sync::Once = std::sync::Once::new();

    WRITTEN.call_once(|| {
        Artisan::route("hello", async |command| {
            let hello: String = command.argument("hello")?;
            let option: Option<String> = command.option("hello")?;

            see(format!("{hello} {option:?}"));

            Ok(())
        })
        .argument("<hello>", "Description for hello arg.")
        .option("--hello [hello]", "Description for hello option.");

        Artisan::route("orders:list", async |command| {
            let format: String = command.argument("format")?;
            let ids: Vec<u64> = command.argument("ids")?;
            let limit: u32 = command.option("limit")?;
            let tags: Vec<String> = command.option("tag")?;
            let detailed: bool = command.option("detailed")?;
            let since: Option<u32> = command.option("since")?;

            see(format!(
                "{format} {ids:?} {limit} {tags:?} {detailed} {since:?}"
            ));

            Ok(())
        })
        .description("List the orders.")
        .argument("[format]", "`json` or `table`.")
        .default("table")
        .argument("[ids...]", "Only these orders.")
        .option("--limit <limit>", "How many.")
        .default("10")
        .option("-t, --tag <tag...>", "Only with this tag.")
        .option("-d, --detailed", "Show every field.")
        .option("--since <since>", "The first year.");

        Artisan::route("orders:nope", async |command| {
            assert_eq!(
                format!("{command:?}"),
                "RouteCommand { name: \"orders:nope\", .. }"
            );

            let _: String = command.argument("nope")?;

            Ok(())
        });

        // A value of `main` goes in with a clone for each run: an `async move` closure that
        // keeps it does not compile.
        let greeting = String::from("Hello");

        Artisan::route("greet", move |command: RouteCommand| {
            let greeting = greeting.clone();

            async move {
                let name: String = command.argument("name")?;

                see(format!("{greeting}, {name}!"));

                Ok(())
            }
        })
        .argument("<name>", "Who to greet.");

        Artisan::route("user:create", async |command: RouteCommand| {
            let name: String = command.argument("name")?;
            let admin = command.prompt.confirm("Is it an admin?").await?;

            command
                .logger
                .success(format!("{name} created (admin: {admin})"));

            Ok(())
        })
        .argument("<name>", "The name of the user.");
    });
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

async fn parse(arguments: &[&str]) -> (u8, String, String) {
    Color::set_enabled(false);

    let out = Buffer::default();
    let err = Buffer::default();
    let mut all = vec!["app".to_string()];

    all.extend(arguments.iter().map(ToString::to_string));

    let code = run(
        all,
        None,
        None,
        Box::new(out.clone()),
        Box::new(err.clone()),
    )
    .await;
    let text = |buffer: Buffer| {
        String::from_utf8_lossy(&buffer.0.lock().unwrap_or_else(PoisonError::into_inner))
            .to_string()
    };

    (code, text(out), text(err))
}

#[tokio::test]
async fn a_route_reads_its_arguments_and_options() {
    routes();

    Artisan::call("hello world --hello=world").await.unwrap();
    Artisan::call("hello world").await.unwrap();

    assert_eq!(seen(), ["world Some(\"world\")", "world None"]);
    assert_eq!(parse(&["hello", "world", "--hello", "world"]).await.0, 0);
    assert_eq!(seen(), ["world Some(\"world\")"]);
}

#[tokio::test]
async fn a_route_reads_values_of_any_type() {
    routes();

    Artisan::call("orders:list").await.unwrap();
    Artisan::call("orders:list json 7 8 --limit 5 -t new -t paid -d --since 2024")
        .await
        .unwrap();

    assert_eq!(
        seen(),
        [
            "table [] 10 [] false None",
            "json [7, 8] 5 [\"new\", \"paid\"] true Some(2024)"
        ]
    );

    let error = Artisan::call("orders:list json 7 s3cr3t")
        .await
        .unwrap_err();

    assert_eq!(error.code, "E_INVALID_ARGUMENTS");
    assert_eq!(
        error.to_string(),
        "the argument `ids` must be a whole number"
    );

    let error = Artisan::call("orders:nope").await.unwrap_err();

    assert_eq!(error.code, "E_INVALID_ROUTE");
    assert_eq!(
        error.to_string(),
        "the route `orders:nope` is not valid: it has no argument `nope`"
    );
}

#[tokio::test]
async fn a_route_may_keep_a_value() {
    routes();

    Artisan::call("greet Ana").await.unwrap();
    Artisan::call("greet Lima").await.unwrap();

    assert_eq!(seen(), ["Hello, Ana!", "Hello, Lima!"]);
}

#[tokio::test]
async fn a_route_is_in_the_list_and_has_a_help() {
    routes();

    assert!(Artisan::has_command("orders:list"));
    assert_eq!(
        Artisan::commands_info("orders").unwrap()["orders:list [options] [format] [ids...]"],
        "List the orders."
    );

    let (code, out, _) = parse(&["orders:list", "--help"]).await;

    assert_eq!(code, 0);
    assert_eq!(
        out,
        "\
Usage:
  app orders:list [options] [format] [ids...]

Description:
  List the orders.

Arguments:
  format              `json` or `table`. (default: \"table\")
  ids                 Only these orders.

Options:
  --limit <limit>     How many. (default: 10)
  -t, --tag <tag...>  Only with this tag.
  -d, --detailed      Show every field.
  --since <since>     The first year.

Global Options:
  --env <env>         The environment the command should run under.
  -h, --help          Display help for command
"
    );
}

#[tokio::test]
async fn a_route_has_the_logger_and_the_prompt() {
    routes();

    let logger = CommandLogger::fake();
    let _prompt = CommandPrompt::fake().answer("Is it an admin?", true);

    Artisan::call("user:create Ana").await.unwrap();

    logger.assert_logged("Ana created (admin: true)");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_route_runs_in_a_task_of_another_thread() {
    routes();

    let task = tokio::spawn(async { Artisan::call("hello world").await });

    task.await.unwrap().unwrap();
    assert_eq!(seen(), ["world None"]);
}
