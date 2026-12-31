# Artisan Console

> **TL;DR** A command is a struct with `#[command]`, whose fields are its arguments and
> options. `cargo artisan` runs it on your machine and the deployed program runs it in
> production, with the same services and settings as your requests.

- [Introduction](#introduction)
- [Writing Commands](#writing-commands)
    - [Command Structure](#command-structure)
    - [Route Commands](#route-commands)
- [Defining Input Expectations](#defining-input-expectations)
    - [Arguments](#arguments)
    - [Options](#options)
    - [Input Types](#input-types)
- [Command I/O](#command-io)
    - [Writing Output](#writing-output)
    - [Output Helpers](#output-helpers)
    - [Asking Questions](#asking-questions)
- [Command Settings](#command-settings)
- [Calling Commands From Code](#calling-commands-from-code)
- [Errors and Exit Codes](#errors-and-exit-codes)
- [Generating the Application Key](#generating-the-application-key)

## Introduction

Artisan is the command line of your application. Every command runs through the program of
your application, so a command reaches your services, your configuration and your database
just as a request does. To see every command, run the program with `--help`, and `list` with
a group to see only its commands:

```shell
cargo artisan --help
cargo artisan list make
```

Each command has a help that shows what it takes:

```shell
cargo artisan help key:generate
```

`cargo artisan` builds your application and runs the command with it. In production, the
program that you deploy runs the same commands, as `./app --help`. Its `main` hands the
arguments to `Ignite::new().console()`, which starts the
[application](../../core/guide/lifecycle.md) and runs the command, and the program exits with
the code of the command:

```rust no_run standalone_crate
use athenna::prelude::*;

#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().display_name("Acme").console().await
}
```

`-v` shows the version of your `Cargo.toml`, and `display_name()` writes the name of your
application in big letters above the help. A program without the application, as a tool of
its own, may read its arguments with `Artisan::parse()`, which gives the exit code:

```rust no_run standalone_crate
# use athenna::prelude::*;
use std::process::ExitCode;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    Artisan::parse(std::env::args())
        .version(env!("CARGO_PKG_VERSION"))
        .await
}
```

## Writing Commands

### Command Structure

A command is a struct with `#[command]` and its name, and an implementation of `Command`,
whose `handle` does the work. The first paragraph of the `///` of the struct is the
description that `list` and `--help` show:

```rust standalone_crate
# use athenna::prelude::*;
/// Exempt an account from its subscription.
#[command("account:exempt")]
struct AccountExempt {
    /// The slug of the account.
    #[argument]
    slug: String,

    /// Remove the exemption.
    #[opt(short = 'r')]
    revoke: bool,
}

impl Command for AccountExempt {
    async fn handle(&mut self) -> Result<()> {
        let action = if self.revoke { "revoked" } else { "granted" };

        self.logger.success(format!("Exemption {action} for {}", self.slug));

        Ok(())
    }
}
```

`#[command]` registers the command when the program is built, so there is nothing to call.
A command of your application with the name of a command of Athenna replaces it, and two
commands of your application with the same name stop the program with both names.

The fields without `#[argument]` or `#[opt]` are the state of the command, as in a service:
`Inject<T>` gives a service, `#[value("app.name")]` a value of the configuration, and any
other field starts with the default of its type. `#[command]` also gives the struct a
`Default`, so it must not derive one.

> [!NOTE]
> A command of another crate is in the program only when the program uses that crate.
> `#[athenna::main]` keeps your `src/lib.rs` in it. When `list` does not show a command of
> another crate of yours, add `use my_crate as _;` to your `main.rs`.

### Route Commands

A small command may be a function instead of a struct. Write it with `Artisan::route`, with
its arguments and options after it, as signatures: `<name>` is required,
`[name]` may be missing, and `--loud` is a flag. The function receives the command, which
reads each value by its name and the type that you ask for, a text, a number, a `bool`, or
an `Option` or a `Vec` of them:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
Artisan::route("greet", async |command| {
    let name: String = command.argument("name")?;
    let loud: bool = command.option("loud")?;
    let text = format!("Hello, {name}!");

    command.logger.success(if loud { text.to_uppercase() } else { text });

    Ok(())
})
.description("Greet somebody.")
.argument("<name>", "Who to greet.")
.option("-l, --loud", "Say it loud.");

Artisan::call("greet Ana --loud").await?;
# Ok(())
# }
```

Each method changes the route at once, so the chain needs no end. The routes must exist
before the arguments are read, so write them in a function with `#[routes(console)]`, usually
in `src/routes/console.rs`, which the application calls first, as the
[lifecycle](../../core/guide/lifecycle.md#route-files) page shows: a route written by a
provider comes too late to be found. A mistake in a route, as a signature that
is not right, stops the program with `E_INVALID_ROUTE` and the name of the route. A value
that does not fit its type fails when the function reads it, after the
[settings](#command-settings) of the route ran.

The function runs once for each call, so a value that it keeps goes in with a clone:

```rust standalone_crate
# use athenna::prelude::*;
let greeting = String::from("Hello");

Artisan::route("greet", move |command| {
    let greeting = greeting.clone();

    async move {
        let name: String = command.argument("name")?;

        command.logger.info(format!("{greeting}, {name}!"));

        Ok(())
    }
})
.argument("<name>", "Who to greet.");
```

| Method | What it does |
| --- | --- |
| `.description(text)` | The description of `list` and `--help` |
| `.argument("<name>", text)` | A required argument; `[name]` may be missing, and `<name...>` takes the rest |
| `.option("-f, --force", text)` | A flag; `--level <level>` takes a value, and `--tag <tag...>` one value each time |
| `.default(text)` | The default of the argument or the option added just before |
| `.load_app()`, `.stay_alive()`, `.env("test")` | The [settings](#command-settings) of a command |

## Defining Input Expectations

### Arguments

A field with `#[argument]` is an argument, in the order of the fields. The type of the field
says if it is required:

```rust standalone_crate
# use athenna::prelude::*;
/// Copy files to a folder.
#[command("files:copy")]
struct CopyFiles {
    /// The folder.
    #[argument]
    target: String,

    /// The name of the copy.
    #[argument(default = "copy")]
    name: String,

    /// The files to copy.
    #[argument]
    files: Vec<String>,
}
# impl Command for CopyFiles {
#     async fn handle(&mut self) -> Result<()> {
#         let _ = (&self.target, &self.name, &self.files);
#         Ok(())
#     }
# }
```

A required argument cannot come after an optional one, and a `Vec` takes the rest of the
values, so it is the last one. `name = "other"` gives the argument another name in the help.

### Options

A field with `#[opt]` is an option. Its name is the name of the field with `-` in the place
of `_`, as `--dry-run`. `short = 'd'` adds a letter, and `default` gives the value when the
option is not typed:

```rust standalone_crate
# use athenna::prelude::*;
/// Send the invoices of the month.
#[command("invoices:send")]
struct SendInvoices {
    /// Show what would be sent, without sending it.
    #[opt(short = 'd')]
    dry_run: bool,

    /// How many invoices to send.
    #[opt(default = 100)]
    limit: u32,

    /// Only the invoices of this customer.
    #[opt]
    customer: Option<String>,

    /// Copy each invoice to this address.
    #[opt(name = "cc")]
    copies: Vec<String>,
}
# impl Command for SendInvoices {
#     async fn handle(&mut self) -> Result<()> {
#         let _ = (self.dry_run, self.limit, &self.customer, &self.copies);
#         Ok(())
#     }
# }
```

You may type a value as `--limit 10` or `--limit=10`, and a `Vec` once for each value, as
`--cc ana@example.com --cc lima@example.com`. `--help`, `-h`, `--version` and `--env` belong
to every command, so a field cannot take them. `-v` shows the version too, but a command may
take it, as `route:list -v`: after the name of that command, `-v` is its own.

### Input Types

| Type | As an argument | As an option |
| --- | --- | --- |
| `String` | Required | Needs a `default` |
| `Option<String>` | May be missing | May be missing |
| `Vec<String>` | The rest of the values | One value each time it is typed |
| `bool` | | A flag |
| A number, as `u32` or `f64` | Checked | Checked |
| An enum with `#[derive(Enum)]` | One of its values, listed in the help | The same |
| `Secret<String>` | Never shown in the help or in an error | The same |
| Any type with `FromStr` | Checked | Checked |

A value that does not fit stops the command before it runs, with the help of the command.
The message never repeats what was typed, so a secret typed in the wrong place does not
reach the terminal or a log.

> [!WARNING]
> The arguments of a program are visible to other users of the computer, in `ps`. Read a
> secret from the environment or ask it with [`secret()`](#asking-questions) instead.

## Command I/O

### Writing Output

Every command has `self.logger`, which writes through the `console` channel of your
[logging](../../logger/guide/logging.md) configuration, or to the terminal when there is no
such channel. Each level has a method:

```rust standalone_crate
# use athenna::prelude::*;
/// Import the users.
#[command("users:import")]
struct ImportUsers;

impl Command for ImportUsers {
    async fn handle(&mut self) -> Result<()> {
        self.logger.info("Reading the file");
        self.logger.warn("The line 7 has no email");
        self.logger.success("42 users imported");

        Ok(())
    }
}
```

The levels are `trace`, `debug`, `info`, `success`, `warn`, `error` and `fatal`.
`self.logger.simple(text)` writes a text without a level, and paints parts of it as
`({bold,green} text)`.

### Output Helpers

| Method | What it writes |
| --- | --- |
| `table()` | A table, with `.head([..])`, `.row([..])` and `.render()` |
| `column(data)` | Two columns, as `list` writes the commands |
| `action(name)` | One line for each thing done, as `CREATE: src/users.rs` |
| `instruction()` | A box of steps, each one with `❯` |
| `sticker()` | A box with a title and lines |
| `task()` | Steps that run in order, each one with its status |
| `spinner(text)` | A spinner, while some work runs |
| `promise_spinner(future)` | A spinner until the future ends |
| `update(text)` | A text that replaces the last one, as a counter |
| `rainbow(text)` | Big letters of many colors |

For example, a table and a task:

```rust standalone_crate
# use athenna::prelude::*;
/// Show the plans.
#[command("plans:show")]
struct ShowPlans;

impl Command for ShowPlans {
    async fn handle(&mut self) -> Result<()> {
        self.logger
            .table()
            .head(["Plan", "Price"])
            .row(["Free", "0"])
            .row(["Pro", "49"])
            .render();

        self.logger
            .task()
            .add("Check the prices", async |task| {
                task.complete();
                Ok(())
            })
            .run()
            .await
    }
}
```

Out of a terminal, as in a pipe or in CI, the spinners and the tasks write only their start
and their end.

### Asking Questions

`self.prompt` asks the user in the terminal. Each question takes its options after it, and
`.await` asks it:

```rust standalone_crate
# use athenna::prelude::*;
/// Create a user.
#[command("user:create")]
struct CreateUser;

impl Command for CreateUser {
    async fn handle(&mut self) -> Result<()> {
        let name = self.prompt.input("What is the name?").default("Ana").await?;
        let password = self.prompt.secret("What is the password?").await?;
        let admin = self.prompt.confirm("Is it an admin?").default(false).await?;
        let plan = self.prompt.list("Which plan?", ["free", "pro"]).default("pro").await?;
        let roles = self.prompt.checkbox("Which roles?", ["customer", "editor"]).await?;

        let _ = password;
        self.logger.success(format!("{name} created ({plan}, admin: {admin}, {roles:?})"));

        Ok(())
    }
}
```

| Method | Gives |
| --- | --- |
| `input(message)` | `String` |
| `secret(message)` | `Secret<String>`, with `*` for each letter typed |
| `confirm(message)` | `bool` |
| `editor(message)` | `String`, written in the editor of `$EDITOR` |
| `list(message, choices)` | The value of the chosen choice |
| `checkbox(message, choices)` | The values of the chosen choices |

Each question accepts `.default()`, `.validate()`, `.filter()`, `.when()`, `.prefix()` and
`.suffix()`. A choice may give a value of any type, as an enum, with
`Choice::new("Credit card").value(Card::Credit)`.

Without a terminal, as in Docker or in CI, each question reads one line of the standard
input. When the input ends, a question takes its default, or fails with `E_NO_ANSWER`. Ctrl+C
or Esc during a question stops the program with the exit code 130.

## Command Settings

The settings come after the name in `#[command]`:

```rust standalone_crate
# use athenna::prelude::*;
/// Process the jobs of the queue.
#[command("queue:work", load_app, stay_alive, env = "production")]
struct Work;

impl Command for Work {
    async fn handle(&mut self) -> Result<()> {
        Ok(())
    }
}
```

| Setting | What it does |
| --- | --- |
| `load_app` | Runs the providers of your application before `handle`. Off by default |
| `stay_alive` | Keeps the application running after `handle`, until Ctrl+C or SIGTERM |
| `env = "test"` | The `APP_ENV` of the command, when `--env` and the environment did not set one |
| `development` | The command exists only in a development build, so the program of production does not carry it |

`--env local` sets `APP_ENV` for any command, before the `.env` file is read.

## Calling Commands From Code

`Artisan::call` runs a command in the same process. Its text is split as a shell does, so a
value with spaces goes in quotes. It skips the settings of the command, unless you call
`.with_settings()`, and gives back the error of the command instead of printing it:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
Artisan::call("list make").await?;
Artisan::call("list 'make'").with_settings().await?;
# Ok(())
# }
```

`Artisan::call_in_child` runs the program of your application in another process, without
a shell, and gives its `stdout`, `stderr` and exit code. A command that fails is not an
error: its exit code tells it. `.input()` answers its questions, and `.path()` runs another
program:

```rust no_run
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
let output = Artisan::call_in_child("user:create").input("Ana\nn\n").await?;

assert_eq!(output.exit_code, Some(0));
# Ok(())
# }
```

The child receives the variables that Athenna read from your `.env` file. `Artisan::has_command("x")`
tells if a command exists, and `Artisan::commands_info("make")` gives the commands of a
group, with what they take and their description.

## Errors and Exit Codes

A command that gives `Ok` exits with 0. An error goes to the `ConsoleExceptionHandler` and
exits with 1:

- An error with the code `E_SIMPLE_CLI` shows only its message.
- With `LOG_PRETTY=true`, it shows the error with its help and where it happened.
- Any other shows `Name: message`.

A mistake in the arguments shows the error and the help of the command, and also exits
with 1. You may write your own handler and register it in `main`, before
`Ignite::new().console()`:

```rust standalone_crate
# use athenna::prelude::*;
struct Handler;

impl athenna::artisan::ExceptionHandler for Handler {
    async fn handle(&self, error: &Exception) {
        eprintln!("The command failed: {}", error.code);
    }
}

ConsoleKernel::register_exception_handler(Handler);
```

## Generating the Application Key

`key:generate` writes a new key to the `APP_KEY` of your `.env` file, for
[encryption](../../crypt/guide/encryption.md). With an environment, it writes the file of
the environment instead, as `.env.test` with `--env test`, when that file exists. When `.env`
does not exist, it creates it from `.env.example`. It keeps the rest of the file, and
refuses to replace a key that is already set:

```shell
cargo artisan key:generate
cargo artisan key:generate --env test
cargo artisan key:generate --force
```

`--show` only shows a new key, without changing any file. Use it on a server, to create the
key of production:

```shell
./app key:generate --show
```
