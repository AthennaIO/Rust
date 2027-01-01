# Deployment

> **TL;DR** Build with `cargo build --release` and you get one program. Put it on the
> server next to its folders, such as `public/` and `resources/`, set the production
> `.env` and run `serve`. The same routes also run on AWS Lambda.

- [Introduction](#introduction)
- [Building for Production](#building-for-production)
    - [Optimizing the Build](#optimizing-the-build)
- [What Goes on the Server](#what-goes-on-the-server)
- [Environment Configuration](#environment-configuration)
- [Running the Server](#running-the-server)
    - [Stopping Gracefully](#stopping-gracefully)
- [AWS Lambda](#aws-lambda)
    - [Building the Function](#building-the-function)
    - [What Changes on Lambda](#what-changes-on-lambda)

## Introduction

When you are ready to put your application in front of real users, you build it for
production, give it a production environment, and keep its server running. This page walks
through each step, on a server of your own, in a container, or on AWS Lambda.

## Building for Production

Your application compiles to a single program. Build it in release mode:

```shell
cargo build --release
```

Cargo writes the program to `target/release/`, with the name of your package, as
`target/release/app`. A release build takes longer than a development one, but it runs much
faster, so always deploy a release build.

### Optimizing the Build

The compiler may also optimize your application and its dependencies together, as one program.
Add this to your `Cargo.toml`:

```toml
[profile.release]
lto = true
codegen-units = 1
```

The program gets smaller and answers a request with less processor. In exchange, the release
build takes longer. Your daily work does not change: `cargo run`, `cargo check` and
`cargo test` do not use this profile.

## What Goes on the Server

The program holds your Rust code, but your application still reads some folders while it
runs. Put them next to the program on your server:

- `public/`, with the files that the server gives as they are.
- `resources/views/`, with your [views](../../view/guide/views.md).
- `src/storage/`, which your application writes to, as uploads and the files of the logs.

Start the program from the folder of your application, the one with `public/` and
`resources/`. When your process manager starts it from somewhere else, give it
`APP_BASE_PATH`, with the folder of your application. It goes in the environment of the
process, as in a unit of systemd, and not in `.env`, which is read from that folder:

```ini
[Service]
Environment=APP_BASE_PATH=/srv/app
ExecStart=/srv/app/app serve
```

## Environment Configuration

Your production environment needs its own settings, in a `.env` file on the server or in the
variables of your host. At least these:

```ini
APP_ENV=production
APP_KEY=base64:...
APP_URL=https://example.com
```

Use another key in production than on your machine: `./app key:generate --show` writes a new
one. The [configuration](../../config/guide/configuration.md) page shows every variable that
Athenna reads, and how to add your own.

## Running the Server

The command `serve` starts the HTTP server:

```shell
./app serve
```

It listens on `HOST` and `PORT`, `0.0.0.0:3000` by default. Run it under a process manager,
such as systemd or your container platform, so it starts with the machine and starts again
when it stops. To deploy a new version, replace the program and restart the process.

### Stopping Gracefully

When your process manager stops the server with SIGTERM, or when you press Ctrl+C, the server
stops accepting connections and lets the requests in the middle finish, up to
`http.shutdown_timeout`, 10 seconds by default. Then your providers shut down, and the program
exits with 0. Keep that time shorter than the time that your process manager waits before it
kills the process, so the server exits on its own.

A second Ctrl+C exits at once, with the code 130. The
[lifecycle](lifecycle.md#stopping-the-application) page tells the whole order.

## AWS Lambda

Your application may also run on AWS Lambda, behind API Gateway or an Application Load
Balancer. Each event becomes a request, which your routes, your middlewares and your handler of
errors answer as the server does.

### Building the Function

Turn on the feature `aws-lambda` of Athenna, and write a second program,
`src/bin/lambda.rs`. With two programs, `default-run` tells `cargo run` which one is the
usual one:

```toml
[package]
name = "app"
default-run = "app"

[dependencies]
athenna-framework = { version = "0.1", features = ["core", "http", "aws-lambda"] }
```

```rust standalone_crate,no_run
use athenna::prelude::*;

#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().http_server().aws_lambda().await
}
```

Build it with [Cargo Lambda](https://www.cargo-lambda.info), which compiles it for the
machines of Lambda:

```shell
cargo lambda build --release --bin lambda
```

It writes the function to `target/lambda/lambda/`, ready for `cargo lambda deploy` or for the
tool that you deploy with. `cargo lambda watch` runs it on your machine, and turns your
requests into events of API Gateway.

### What Changes on Lambda

- The boot is the same as the one of the server, once for each start of the function. Lambda
  stops the function by itself, so `shutdown()` of your providers does not run.
- Logs go to the standard output, which CloudWatch reads.
- An answer is sent whole, so an [event stream](../../http/guide/responses.md#streamed-responses)
  never ends there: use the server for streams.
- The address of the client comes from API Gateway, or, behind a load balancer, from the last
  address of `X-Forwarded-For`, which the load balancer writes.
- In production, the application answers only the host of `APP_URL` and its subdomains, so set
  `APP_URL` to the address of your API, or list its hosts in `http.trusted_hosts`.
- A REST API of API Gateway puts its stage in the path, as `/prod/orders`. Set
  `AWS_LAMBDA_HTTP_IGNORE_STAGE_IN_PATH=true` so your routes receive `/orders`.
- The program needs the variables that Lambda gives, as `AWS_LAMBDA_RUNTIME_API`. Outside of
  Lambda, it stops with `E_AWS_LAMBDA`.
