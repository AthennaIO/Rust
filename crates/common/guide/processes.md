# Processes

> **TL;DR** `Exec::command()` runs another program, such as `git` or `ffmpeg`, and gives
> you what it wrote. It never goes through a shell and never blocks the other requests
> while it waits.

- [Introduction](#introduction)
- [Running Processes](#running-processes)
    - [Process Output](#process-output)
    - [Arguments](#arguments)
    - [Failed Processes](#failed-processes)
    - [Shell Commands](#shell-commands)
- [Process Options](#process-options)
    - [Working Directory](#working-directory)
    - [Timeouts](#timeouts)
    - [Environment Variables](#environment-variables)
    - [Input](#input)
- [Concurrent Processes](#concurrent-processes)
- [Installing Crates](#installing-crates)
- [Running Your Own Commands](#running-your-own-commands)

## Introduction

Sometimes your application needs a program of the computer, such as `git`, `ffmpeg` or
`cargo`. `Exec` runs it, waits for its end, and gives you what it wrote. It never blocks
the other requests while it waits.

`Exec::command()` describes the program to run. Nothing happens until you `await` it, so
you may chain its options before:

```rust
use athenna::prelude::*;

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let output = Exec::command("echo Hello Ana").await?;

assert_eq!(output.stdout, "Hello Ana");
assert_eq!(output.exit_code, Some(0));
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Running Processes

`Exec::command()` receives the program and its arguments in one text, split by the
spaces. It never goes through a shell, so `&&`, `|` and `$HOME` are only text:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let output = Exec::command("echo $HOME && ls").await?;

assert_eq!(output.stdout, "$HOME && ls");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

When the program does not exist, the error says which one:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let error = Exec::command("does-not-exist --verbose").await.unwrap_err();

assert_eq!(error.to_string(), "could not use `does-not-exist`: it does not exist");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Process Output

A process gives a `CommandOutput`, with these fields:

| Field | What it has |
| --- | --- |
| `stdout` | The normal output, without the last line break |
| `stderr` | The error output, without the last line break |
| `exit_code` | The exit code, or `None` when a signal stopped the program |

You may also take the fields apart:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let CommandOutput { stdout, stderr, .. } = Exec::command("echo Hello Ana").await?;

assert_eq!(stdout, "Hello Ana");
assert_eq!(stderr, "");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Arguments

To keep a space inside an argument, write `\ `. You may also add one argument at a time
with `arg()`. It is sent as it is, with its spaces and quotes:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let split = Exec::command("echo Ana    Lima").await?;
let escaped = Exec::command(r"echo Ana\ \ Lima").await?;
let added = Exec::command("echo").arg("Ana    Lima").await?;

assert_eq!(split.stdout, "Ana Lima");
assert_eq!(escaped.stdout, "Ana  Lima");
assert_eq!(added.stdout, "Ana    Lima");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

Prefer `arg()` for a value that came from a user, such as the name of a file. It is
always one argument, whatever it has inside.

### Failed Processes

An exit code that is not `0` is an error, `CommonError::CommandFailed`, with the program,
its exit code and its error output:

```rust
# use athenna::prelude::*;
use athenna::common::CommonError;

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let error = Exec::shell("echo oops >&2; exit 3").await.unwrap_err();

assert_eq!(error.to_string(), "`sh` failed with the exit code 3");
assert_eq!(
    error,
    CommonError::CommandFailed {
        program: "sh".to_string(),
        exit_code: Some(3),
        stderr: "oops".to_string(),
    }
);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The message has only the name of the program, never its arguments, which may have a
secret. With `?`, it becomes an `Exception` with the code `E_COMMON_COMMAND_FAILED`. See
[Error Handling](errors.md).

When a failure is a normal answer of the program, call `reject(false)`. The output comes
back, with its `exit_code`:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let output = Exec::shell("echo oops >&2; exit 3").reject(false).await?;

assert_eq!(output.exit_code, Some(3));
assert_eq!(output.stderr, "oops");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Shell Commands

`Exec::shell()` runs a text in the shell of the system: `sh -c` on Unix and `cmd /C` on
Windows. The shell reads `&&`, `|`, `>` and variables:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let output = Exec::shell("echo Ana && echo Bia | tr B L").await?;

assert_eq!(output.stdout, "Ana\nLia");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

> [!WARNING]
> Never interpolate untrusted input into a shell command. A text that came from a user
> could run any program. Use `Exec::command()` with `arg()` for that.

## Process Options

These methods change how the program runs. Call them before the `await`:

| Method | What it does |
| --- | --- |
| `arg(value)` | Adds one argument, as it is |
| `cwd(folder)` | Runs the program in another folder |
| `env(key, value)` | Sets an environment variable for the program |
| `input(text)` | Sends a text to the input of the program |
| `reject(false)` | Returns the output when the exit code is not `0`, instead of an error |
| `timeout(time)` | Stops the program when it takes longer than this |

A `Command` may be cloned, to run it again with the same options.

### Working Directory

The program runs in the current folder of your application by default. `cwd()` chooses
another one. Here, `folder` has only the file `report.pdf`:

```rust
# use athenna::prelude::*;
# let folder = std::env::temp_dir().join(Str::uuid().to_string());
# std::fs::create_dir_all(&folder)?;
# std::fs::write(folder.join("report.pdf"), "")?;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let output = Exec::command("ls").cwd(&folder).await?;

assert_eq!(output.stdout, "report.pdf");
# Ok::<(), Exception>(())
# })?;
# std::fs::remove_dir_all(&folder)?;
# Ok::<(), Exception>(())
```

The folders of [Paths and Files](files.md) work here too, such as `cwd(Path::storage("app"))`.

### Timeouts

`timeout()` stops a program that takes too long, and fails with `CommonError::Timeout`.
With `?`, it becomes an `Exception` with the status 504 and the code `E_TIMEOUT`:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let error = Exec::command("sleep 1").timeout(10.milliseconds()).await.unwrap_err();

assert_eq!(error.to_string(), "it did not finish in 10ms");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A command may also go in a [time limit](concurrency.md#time-limits) of `Timeout`. When a command is
dropped before its end, its program is stopped. The programs that it started in turn,
such as the ones of a shell, may keep running.

### Environment Variables

The program receives the environment variables of the process of your application.
`env()` adds one more, or replaces one, only for this program:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let output = Exec::command("printenv GREETING").env("GREETING", "Hello Ana").await?;

assert_eq!(output.stdout, "Hello Ana");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Input

`input()` sends a text, or bytes, to the input of the program. It is written while the
output is read, so a large input never blocks the program:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let output = Exec::command("sort").input("Lima\nAna\n").await?;

assert_eq!(output.stdout, "Ana\nLima");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

Without `input()`, the program receives an empty input, unless it is an `Exec::artisan()`.

## Concurrent Processes

A command is a normal `async` operation, so you may run many of them at the same time with
`concurrently()`. See [Concurrency](concurrency.md) for the details:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let outputs = vec!["Ana", "Lima"]
    .concurrently(async |name| Ok(Exec::command("echo").arg(name).await?.stdout))
    .await?;

assert_eq!(outputs, ["Ana", "Lima"]);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Installing Crates

`Exec::install()` adds crates to your project with `cargo add`. The flags of `cargo add`,
such as `--dev`, go in `arg()`:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Exec::install(["serde", "serde_json"]).await?;
Exec::install(["fake"]).arg("--dev").await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Running Your Own Commands

`Exec::artisan()` runs your own application again, with other arguments, as a command of
its terminal, such as `migration:run`. Its input and output are the ones of the terminal,
so `stdout` and `stderr` are empty, and `input()` is not sent:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Exec::artisan(["migration:run", "--force"]).await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

These are the ways to create a command:

| Method | What it runs |
| --- | --- |
| `Exec::command(text)` | A program with its arguments, without a shell |
| `Exec::shell(text)` | A text in the shell of the system |
| `Exec::install(crates)` | `cargo add`, with the crates |
| `Exec::artisan(args)` | Your own application, with other arguments |
