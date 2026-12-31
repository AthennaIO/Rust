# ioc

> Create services, inject them and expose them as facades.

- Crate: `athenna-ioc`, with its macros in `athenna-ioc-macros`
- Candidates in Rust: no crate, built here
- Depends on: [common](common.md). The code of `#[value]` is written in the project and calls its `config`, so this crate does not depend on [config](config.md)
- Guide: [Service Container](../../crates/ioc/guide/container.md), [Service Providers](../../crates/ioc/guide/providers.md), [Facades](../../crates/ioc/guide/facades.md)

## Decisions

- A service is a struct with `#[service]`, found by its type. Only `Ioc::has()` and `Ioc::list()` read a name, and they never create a service. One that does not exist does not compile.
- A field `Inject<T>` receives a service. It is found on its first use, so two services may receive each other.
- A field with `#[value("app.name")]` receives one value of the configuration, and a field `Section<T>` a whole section.
- The default is singleton.
- `Ioc::instance(value)` replaces a service in a test. `#[service]` on the `impl` lets a test replace one method with `Type::mock().method()`, only with the feature `testing`, which `athenna-test` turns on. The mock keeps the arguments with their types and what each call returned (`call.return_value::<T>()`), answers by call or by arguments, and has the asserts of its calls, approved with the plan of `test` on 2026-12-24.
- A facade is a struct whose functions call `Ioc::get()`.
- A provider is a struct with `#[provider]` and the trait `Provider`. `applications()` lists the applications that run it, all of them by default.
- `Ioc::has(name)` and `Ioc::list()` find a service by the path of its type or by its name (decided on 2026-12-24). Every `#[service]` registers itself for them, so they only know the services in the binary. `Ioc::list()` shows the lifetime.
- `Application` has `Http`, `Console`, `Cron` and `Worker`, approved on 2026-12-24.

## What the boot of `core` calls

- `Ioc::check()`, after `Config::load()`: a `#[value]` whose key does not exist, and has no `default`, stops the application.
- The providers, from the hidden `__private::PROVIDERS` (done on 2026-12-30): `register()` of all of them, then `boot()`, one at a time, the ones of Athenna first and then the ones of the project, each group by name, and `shutdown()` at the end, in the reverse order. See [core](core.md).

## Security

- The messages of `Ioc::check()` have the names of the services and of the keys, never the values.
- A normal build has no mocks: the hooks of `#[service]` on an `impl` are written only with the feature `testing`, which `athenna-test` turns on in `[dev-dependencies]`.

## Performance and memory

- Resolving a singleton costs a read lock and a clone of an `Arc`. Two threads that ask for a new singleton at the same time create it once.
- Without the feature `testing`, a method of a service is exactly the code that was written.
- Each `#[service]` adds one static entry to a list in the binary. Nothing runs when the program starts: only `Ioc::check()`, `Ioc::has()` and `Ioc::list()` read it.

## Limits

- A service whose creation needs itself, through `Ioc::get()` inside a `#[service] fn`, would never end. The container stops the program with the chain of services instead (`std::process::abort`, because the stack would overflow anyway).
- A crate that the binary never uses is left out of it by Rust, with its services and providers. `use my_crate as _;` brings it back.
- The names of `Ioc::list()` come from `std::any::type_name`, whose text Rust may change between versions. They are for showing, not for saving.
- A test cannot replace a generic method, a `const fn`, or one that returns a reference. `Type::mock().method()` says why, and `Ioc::instance()` replaces the whole service.
- The arguments of the calls are kept as `{:?}` writes them, so two different secrets look the same (`***`), and the order of a `HashMap` may change.
