# Console Tests

> **TL;DR** `TestCommand::run` runs a command of your application in another process, as a
> user does, and gives you its output and exit code to check. To use mocks, call it in the
> same process with `Artisan::call`.

- [Introduction](#introduction)
- [Running Commands](#running-commands)
    - [Answering Questions](#answering-questions)
    - [Choosing the Program](#choosing-the-program)
- [Output Assertions](#output-assertions)
- [Testing in the Same Process](#testing-in-the-same-process)

## Introduction

A command is tested as the user runs it: `TestCommand::run` runs the program of your
application in another process, with the command, and gives what it wrote and its exit code.
It comes with the feature `test` of the `athenna` dev-dependency:

```toml
[dev-dependencies]
athenna-framework = { version = "0.1", features = ["test"] }
```

## Running Commands

Write the test in the `tests/` folder of your application, where Cargo builds the program
before the tests, so there is nothing to set up:

```rust no_run
use athenna::prelude::*;

#[athenna::test]
async fn greets_the_user() {
    let output = TestCommand::run("greet Ana").await;

    output.assert_succeeded();
    output.assert_logged("Hello, Ana!");
}
#
# fn main() {}
```

The text of the command is split as a shell does, so a value with spaces goes in quotes, as
`greet 'Ana Lima'`. The child receives the variables that Athenna read, as `APP_ENV=test`.

> [!WARNING]
> A command does its real work in a test. `key:generate` without `--show`, for example,
> writes the key to the `.env.test` file of your project, or to `.env` when there is none.

### Answering Questions

`.input()` sends text to the standard input of the program. Without a terminal, each
[question](console.md#asking-questions) reads one line of it:

```rust no_run
# use athenna::prelude::*;
#[athenna::test]
async fn creates_an_admin() {
    let output = TestCommand::run("user:create").input("Ana\ny\n").await;

    output.assert_logged("Ana created (admin: true)");
}
#
# fn main() {}
```

### Choosing the Program

When the package has more than one program, choose the one of the tests with
`TestCommand::set_artisan_path`, or the one of a single command with `.path()`. Cargo gives
the path of each program to the tests, as `env!("CARGO_BIN_EXE_worker")`:

```rust no_run standalone_crate
# use athenna::prelude::*;
#[athenna::test]
async fn runs_the_worker() {
    TestCommand::set_artisan_path("target/debug/app");

    TestCommand::run("list make").await.assert_succeeded();
    TestCommand::run("work").path("target/debug/worker").await.assert_succeeded();
}
#
# fn main() {}
```

## Output Assertions

The assertions leave the colors out, and show what was written when they fail:

| Method | Checks that |
| --- | --- |
| `assert_succeeded()` | The exit code is 0 |
| `assert_failed()` | The exit code is not 0 |
| `assert_exit_code(code)` | The exit code is `code` |
| `assert_is_not_exit_code(code)` | The exit code is not `code` |
| `assert_logged(text)` | `stdout` or `stderr` has the text |
| `assert_not_logged(text)` | Neither has the text |
| `assert_log_matches(pattern)` | `stdout` or `stderr` matches the regular expression |
| `assert_log_not_matches(pattern)` | Neither matches it |

`stdout()` and `stderr()` look at one stream only, and `output` keeps the text as it was
written:

```rust no_run
# use athenna::prelude::*;
#[athenna::test]
async fn fails_without_the_file() {
    let output = TestCommand::run("users:import missing.csv").await;

    output.assert_failed();
    output.stderr().assert_logged("missing.csv");
    output.stdout().assert_not_logged("users imported");

    assert!(output.output.stderr.contains("Exception"));
}
#
# fn main() {}
```

## Testing in the Same Process

To replace a service with a [mock](../../test/guide/testing.md#mocks-and-fakes), run the command in the same
process with `Artisan::call`. `CommandLogger::fake()` keeps what `self.logger` writes, with
the same assertions, and `CommandPrompt::fake()` answers the questions:

```rust standalone_crate
# use athenna::prelude::*;
use athenna::artisan::{CommandLogger, CommandPrompt};

/// Create a user.
#[command("user:create")]
struct CreateUser;

impl Command for CreateUser {
    async fn handle(&mut self) -> Result<()> {
        let name = self.prompt.input("What is the name?").await?;

        self.logger.success(format!("{name} created"));

        Ok(())
    }
}

#[athenna::test]
async fn creates_the_user() -> Result<()> {
    let logger = CommandLogger::fake();
    let prompt = CommandPrompt::fake().answer("What is the name?", "Ana");

    Artisan::call("user:create").await?;

    logger.stdout().assert_logged("Ana created");
    prompt.assert_asked("What is the name?");

    Ok(())
}
#
# fn main() {}
```

A command is also a plain struct, so a test may build it and call `handle`:

```rust standalone_crate
# use athenna::prelude::*;
/// Exempt an account.
#[command("account:exempt")]
struct AccountExempt {
    /// The slug of the account.
    #[argument]
    slug: String,
}

impl Command for AccountExempt {
    async fn handle(&mut self) -> Result<()> {
        self.logger.success(format!("{} exempted", self.slug));

        Ok(())
    }
}

#[athenna::test]
async fn exempts_the_account() -> Result<()> {
    let mut command = AccountExempt { slug: "acme".to_string() };

    command.handle().await
}
#
# fn main() {}
```
