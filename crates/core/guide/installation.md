# Installation

> **TL;DR** Run `cargo add athenna-framework` in a new project and call it `athenna` in
> your code. You start with configuration, services, logs and a console, and everything
> else, such as `http` or `test`, is a feature you turn on when you need it.

- [Introduction](#introduction)
- [Creating a Project](#creating-a-project)
- [Your First Command](#your-first-command)
- [Your First Route](#your-first-route)
- [Your First Test](#your-first-test)
- [Adding Packages](#adding-packages)
    - [Smaller Projects](#smaller-projects)
- [Next Steps](#next-steps)

## Introduction

Athenna gives one foundation to many kinds of application: an API, a site, a command line
tool, a serverless function. Your project starts small, with configuration, services, logs
and a console, and you add the rest when you need it. In this page you create a project, run
a command, answer a request and test it.

## Creating a Project

Athenna needs Rust 1.100 or newer. Install it from [rustup.rs](https://rustup.rs), or update
the one you have:

```shell
rustup update stable
```

Then create a project and add Athenna to it:

```shell
cargo new hello
cd hello
cargo add athenna-framework
```

The package is called `athenna-framework`, and your code calls it `athenna`.

> **Caution** Do not run `cargo add athenna`, even when an error of the compiler suggests it.
> That name on crates.io belongs to another project, which has nothing to do with this
> framework.

Replace `src/main.rs`. This is the whole `main` of most applications, and it never needs to
change:

```rust standalone_crate,no_run
use athenna::prelude::*;

#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().console().await
}
```

Create a `.env` file at the root of the project, for the settings of your machine:

```ini
APP_ENV=local
```

Last, create `.cargo/config.toml` with a short name to run your application. This guide uses
it in every command:

```toml
[alias]
artisan = "run --quiet --"
```

## Your First Command

Your code lives in `src/lib.rs` and its modules. Create the file with a command:

```rust standalone_crate
use athenna::prelude::*;

/// Say hello to someone.
#[command("hello")]
pub struct HelloCommand {
    /// Who receives the greeting.
    #[argument]
    pub name: String,
}

impl Command for HelloCommand {
    async fn handle(&mut self) -> Result<()> {
        self.logger.info(format!("Hello, {}!", self.name));

        Ok(())
    }
}
```

There is nothing to register: `#[command]` already tells Athenna about it. The first build
compiles every dependency, so it takes a few minutes. The next ones take seconds:

```shell
cargo artisan hello Ana
```

Run `cargo artisan --help` to see all the commands of your application. The
[Artisan Console](../../artisan/guide/console.md) page covers options, questions and tables.

## Your First Route

A command line tool is ready at this point. To answer requests, add the feature `http`:

```shell
cargo add athenna-framework --features http
```

Put a route in `src/lib.rs`:

```rust standalone_crate
use athenna::prelude::*;

#[routes]
pub fn http() {
    Route::get("/", async |ctx: Context| {
        ctx.response.send(json!({ "hello": "world" }))
    });
}
```

The feature also brings the commands `serve` and `route:list`. Start the server, and open
[http://localhost:3000](http://localhost:3000):

```shell
cargo artisan serve
```

## Your First Test

The asserts, the mocks and the test client are in the feature `test`. Add it to the
dependencies of development only, so your program never carries it:

```shell
cargo add --dev athenna-framework --features test
```

Then create `tests/home.rs`. It calls your route without opening a port:

```rust standalone_crate
use athenna::prelude::*;
# #[routes]
# pub fn http() {
#     Route::get("/", async |ctx: Context| ctx.response.send(json!({ "hello": "world" })));
# }

#[athenna::test(http)]
async fn the_home_says_hello() {
    TestRequest::new()
        .get("/")
        .await
        .assert_status_code(200)
        .assert_body_contains(json!({ "hello": "world" }));
}
# the_home_says_hello();
```

Each file of `tests/` is a program of its own, so `cargo test` runs this one as it is. When a
file has many tests, prefer [nextest](https://nexte.st), which runs each test in its own
process, so one never sees the routes or the mocks of another:

```shell
cargo install cargo-nextest --locked
cargo nextest run
```

## Adding Packages

Every package of Athenna is a feature, and Cargo only compiles the ones you ask for. Add them
as your project grows, one or many at a time:

```shell
cargo add athenna-framework --features validator,cache
```

When a page of this guide needs a feature, its first line is the command that adds it. These
are the ones you will use first:

| Feature | What it adds |
| --- | --- |
| `http` | [Routes](../../http/guide/routing.md), controllers, middlewares, sessions and uploads. |
| `validator` | [Validation](../../validator/guide/validation.md) of the data that you receive. |
| `view` | [Views](../../view/guide/views.md) with Edge templates. |
| `vite` | [React and assets](../../vite/guide/vite.md), with Vite. |
| `cache` | A [cache](../../cache/guide/cache.md) in memory. With `redis`, also in Redis. |
| `storage` | [Files](../../storage/guide/storage.md) on the disk. With `s3`, also in Amazon S3, R2 and MinIO. |
| `crypt` | [Encryption](../../crypt/guide/encryption.md) and [hashing](../../crypt/guide/hashing.md). |
| `http-client` | A [client](../../common/guide/http-client.md) to call other APIs. |
| `websocket` | A [client](../../websocket/guide/websocket.md) of WebSockets. With `http`, also [routes](../../websocket/guide/server.md), and with `channels`, [channels](../../websocket/guide/channels.md). |
| `swagger` | The [documentation of your API](../../http/guide/openapi.md), written from your routes. |
| `test` | [Asserts, mocks and test clients](../../test/guide/testing.md), for `--dev`. |

When the compiler does not find a type that this guide shows, as `Route` or `Cache`, the
feature of its page is probably missing.

### Smaller Projects

A library does not need a console or an application. Without the default feature, `core`, you
choose each package:

```shell
cargo add athenna-framework --no-default-features --features validator
```

## Next Steps

- [Coding with AI Agents](../../cli/guide/agents.md): teach your coding agent to write Athenna
  code, with one command.
- [Directory Structure](structure.md): where each file goes, and how the folders grow with your
  project.
- [Configuration](../../config/guide/configuration.md): the settings of each environment.
- [Service Container](../../ioc/guide/container.md): how your code receives what it uses.
- [Routing](../../http/guide/routing.md): groups, names and parameters of routes.
- [Deployment](deployment.md): one program on a server, in a container or on AWS Lambda.
