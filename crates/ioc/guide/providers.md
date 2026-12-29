# Service Providers

- [Introduction](#introduction)
- [Writing Service Providers](#writing-service-providers)
    - [The Register Method](#the-register-method)
    - [The Boot Method](#the-boot-method)
    - [The Shutdown Method](#the-shutdown-method)
- [Choosing Where Providers Run](#choosing-where-providers-run)
- [Finding Providers](#finding-providers)
- [Testing Providers](#testing-providers)

## Introduction

Service providers are where your application gets ready. Some things cannot happen when a
service is created, because they need to wait: connecting to the database, warming a cache,
reading the routes. A provider does them when the application starts, and undoes them when it
stops.

Athenna's own packages are started by their providers too, so your application and the
framework get ready the same way.

## Writing Service Providers

A provider is a struct with `#[provider]` that implements `Provider`. Write only the methods
it needs:

```rust standalone_crate
use athenna::prelude::*;

#[provider]
struct AppProvider;

impl Provider for AppProvider {
    async fn boot(&self) -> Result<()> {
        println!("the application is ready");

        Ok(())
    }
}
```

When the application starts, Athenna runs the `register()` of every provider, then the
`boot()` of every provider. When it stops, it runs their `shutdown()`. An error of
`register()` or `boot()` stops the application before it takes the first request.

### The Register Method

Use `register()` to put values in the [service container](container.md), before any `boot()`
runs:

```rust standalone_crate
# use athenna::prelude::*;
#[service]
struct Prices {
    #[value("app.prices.fee", default = 5)]
    fee: u32,
}

#[provider]
struct PricesProvider;

impl Provider for PricesProvider {
    async fn register(&self) -> Result<()> {
        Ioc::instance(Prices { fee: 9 });

        Ok(())
    }
}
```

### The Boot Method

Use `boot()` to prepare what needs `.await`. Every service already exists, so you may use any
of them:

```rust standalone_crate
# use athenna::prelude::*;
#[service]
struct Cache;

impl Cache {
    async fn warm(&self) -> Result<()> {
        sleep(1.milliseconds()).await;

        Ok(())
    }
}

#[provider]
struct CacheProvider;

impl Provider for CacheProvider {
    async fn boot(&self) -> Result<()> {
        Ioc::get::<Cache>().warm().await
    }
}
```

### The Shutdown Method

Use `shutdown()` to close what the provider opened, such as connections. An error of one
provider is reported, and the others still run.

## Choosing Where Providers Run

An application runs as an HTTP server, as a command of `artisan`, as the scheduler of cron
jobs, or as a worker of the queues. A provider runs in all of them, unless `applications()`
says otherwise:

```rust standalone_crate
# use athenna::prelude::*;
#[provider]
struct RoutesProvider;

impl Provider for RoutesProvider {
    fn applications(&self) -> Vec<Application> {
        vec![Application::Http, Application::Console]
    }
}
```

The kinds are `Application::Http`, `Application::Console`, `Application::Cron` and
`Application::Worker`.

## Finding Providers

There is no list of providers to keep: `#[provider]` registers the struct by itself. A
provider of your binary is always found, and so is a provider of a crate that your binary
uses.

> [!WARNING]
> Rust leaves out of the binary a crate that nothing uses, with its providers and services,
> and nothing tells you. When your project has a `src/lib.rs`, as it does to have tests in
> `tests/`, and your `main.rs` uses nothing of it, write `use my_app as _;` in `main.rs`,
> with the name of your crate. Do the same for any crate of yours that has only providers or
> services.

## Testing Providers

A provider is a struct, so a test may call its methods:

```rust standalone_crate
# use athenna::prelude::*;
#[provider]
struct AppProvider;

impl Provider for AppProvider {
    async fn boot(&self) -> Result<()> {
        Ok(())
    }
}

# tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
AppProvider.boot().await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```
