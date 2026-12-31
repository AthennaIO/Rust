# Application Lifecycle

> **TL;DR** One `main` with `#[athenna::main]` runs everything, and `Ignite` picks the
> command. The application checks its configuration and services, runs the providers, and
> only then answers. At Ctrl+C or SIGTERM it finishes the requests in the middle and shuts
> down in order.

- [Introduction](#introduction)
- [The Main Function](#the-main-function)
    - [Before the Runtime](#before-the-runtime)
    - [Exit Codes and Panics](#exit-codes-and-panics)
- [Starting the Application](#starting-the-application)
    - [The Console](#the-console)
    - [The HTTP Server](#the-http-server)
    - [Firing the Application](#firing-the-application)
    - [Options](#options)
- [The Boot](#the-boot)
    - [Route Files](#route-files)
    - [The Order of the Providers](#the-order-of-the-providers)
- [Stopping the Application](#stopping-the-application)

## Introduction

You feel more confident with a tool when you know how it works. This page follows an
Athenna application from the moment its program starts until it stops: what it reads, in
which order your providers run, and what happens at Ctrl+C. Each step links to the page that
covers it, and a rough picture of the whole is enough to start.

## The Main Function

Every application has one `main`, in `src/main.rs`, with `#[athenna::main]`. It hands the
arguments of the program to `Ignite`, which runs the command that they name, as `serve` or
`route:list`:

```rust standalone_crate,no_run
use athenna::prelude::*;

#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().console().await
}
```

So one program does everything: `./app serve` starts the HTTP server, and `./app route:list`
lists the routes, with the same configuration and the same services.

The rest of your code lives in `src/lib.rs` and its modules. Rust leaves out of a program a
crate that it never names, with its commands, providers and routes, and nothing tells you.
`#[athenna::main]` names your library for you, so `main` never needs to.

### Before the Runtime

Before Tokio starts, `#[athenna::main]` prepares the process:

1. When `APP_BASE_PATH` is set, it becomes the current folder, so every relative path of the
   application starts there. Without it, the folder where the program started is the folder of
   the project.
2. It finds the command of the arguments, and its environment: `--env`, or the `env` setting of
   the command when nothing else gave one.
3. It reads `.env`, or the file of the environment, as `.env.test`, as the
   [configuration](../../config/guide/configuration.md) page explains.
4. It gives the variables of that file to the process, without replacing the ones that the
   process already has, so libraries that read the environment themselves, as the SDK of AWS,
   see them too.
5. It sets `APP_NAME` and `APP_VERSION` from your `Cargo.toml` when nothing set them, and
   `ATHENNA_VERSION`, as `Athenna Framework v0.1.0`.

Then it starts a runtime of Tokio with a thread for each core, and runs your `main` in it.

To read another file instead of the `.env` of the environment, give its path to
`#[athenna::main]`. A relative path starts at the folder of the project, and the variables of
that file go to the process too:

```rust standalone_crate,no_run
# use athenna::prelude::*;
#[athenna::main(env_path = "config/.env")]
async fn main() -> Result<()> {
    Ignite::new().console().await
}
```

When the file does not exist, the program stops with `E_ENV_FILE`. Your tests keep reading
`.env.test`.

### Exit Codes and Panics

`main` may return a `Result` or nothing. An error that reaches the end of `main` stops the
application: Athenna writes it with `Log::fatal()` to the channel `exception`, with its help
and where it happened when `LOG_PRETTY` is on, and the program exits with 1. A command that
fails exits with its own code, and its error is written once, by the
[handler of the console](../../artisan/guide/console.md#errors-and-exit-codes).

A panic is written once, as `fatal` too, with the file and the line of your code where it
happened and, in a request, the id, the method and the path of the request. A panic in a
request only ends that request, which answers 500: the server keeps running. A panic in
`main` itself exits with 1.

## Starting the Application

`Ignite` starts the application. Its options come first, and then the application, which
`.await` runs until it ends.

### The Console

`.console()` runs the command of the arguments of the program, as shown above. A command runs
the providers of your application only when it has the `load_app`
[setting](../../artisan/guide/console.md#command-settings), so a command that needs no
database starts fast. `display_name()` writes the name of your application in big letters
above the help:

```rust standalone_crate,no_run
# use athenna::prelude::*;
#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().display_name("Acme").console().await
}
```

### The HTTP Server

`.http_server()` starts the [HTTP server](../../http/guide/server.md), on `http.host` and
`http.port`, and keeps it running until Ctrl+C or SIGTERM. The command `serve` does the same,
so the `main` above already serves your application with `./app serve`. You may also write a
program that only serves, and choose its host and port:

```rust standalone_crate,no_run
# use athenna::prelude::*;
#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().http_server().host("127.0.0.1").port(4000).await
}
```

### Firing the Application

`.fire()` starts the application without running anything: the configuration, the routes and
every provider, as a script needs. `#[athenna::main]` shuts the providers down when `main`
ends:

```rust standalone_crate,no_run
# use athenna::prelude::*;
#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().fire().await?;

    Log::info("Every service is ready");

    Ok(())
}
```

### Options

| Option | What it does |
| --- | --- |
| `.boot_logs(false)` | Writes no log when a provider boots or the server starts. On by default for a server, off for commands |
| `.shutdown_logs(false)` | Writes no log when a provider shuts down. On by default for a server, off for commands |
| `.display_name("Acme")` | The big title of the help of the console |
| `.host("127.0.0.1")`, `.port(4000)` | Where the HTTP server listens, instead of `http.host` and `http.port` |

## The Boot

Before the first request or the first command, the application boots, in this order:

1. It checks the [configuration](../../config/guide/configuration.md): a variable that is
   missing or wrong stops the application, with every mistake at once. Then it checks the
   [services](../../ioc/guide/container.md).
2. It gives the folders of `rc.directories` to `Path`, as `views` in `templates`.
3. It calls your route files, so the routes exist in a command too, for `route:list` and
   `Route::url()`.
4. It runs the `register()` of every [provider](../../ioc/guide/providers.md) of the
   application, and then the `boot()` of every one. An error of one stops the application,
   before it takes the first request.

The checks of the configuration and of the services run once in the process, so a value
that a provider or a test changes with `Config::set()` stays when another application starts
in the same process.

### Route Files

Your routes live in functions with `#[routes]`, usually in `src/routes/http.rs`, and the
commands of `Artisan::route()` in functions with `#[routes(console)]`, in
`src/routes/console.rs`. The boot calls them once, so you never call them yourself:

```rust standalone_crate
# use athenna::prelude::*;
#[routes]
pub fn http() {
    Route::get("/", async |ctx: Context| ctx.response.send("Hello World"));
}

#[routes(console)]
pub fn console() {
    Artisan::route("greet", async |command| {
        command.logger.info("Hello!");

        Ok(())
    });
}
```

The console routes are called before the arguments are read, so their commands are found
like any other.

### The Order of the Providers

The providers run one at a time, always in the same order: the ones of Athenna first, then
the ones of your application, each group by name. So the logger, the cache and the other
services of Athenna are ready when your `boot()` runs. They shut down in the reverse order.

## Stopping the Application

A server stops at Ctrl+C or at SIGTERM, which is what a process manager or a container
platform sends. It stops accepting connections, waits for the requests in the middle, up to
`http.shutdown_timeout`, and then runs the `shutdown()` of the providers, in the reverse order
of their boot, so your connections close after the last request that needed them.

A second Ctrl+C exits at once, with the code 130, without waiting for the requests or the
providers. A command with `stay_alive` stops the same way.
