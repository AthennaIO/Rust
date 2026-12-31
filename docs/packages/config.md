# config

> Read environment variables and the configuration of the application.

- Crate: `athenna-config`
- In Rust: serde, linkme, and regex for the reader of `.env` files
- Depends on: [common](common.md)
- Guide: [Configuration](../../crates/config/guide/configuration.md)

## How it looks

A config is a struct, read from the environment. This is the same idea as the `Section` of Laravel for Rust:

```rust
use athenna::prelude::*;

#[section("services.billing")]
pub struct Billing {
    #[env("BILLING_URL", default = "http://localhost:3300")]
    pub url: String,

    #[env("BILLING_API_KEY")]
    pub api_key: Option<Secret<String>>,

    #[env("BILLING_TIMEOUT", seconds, default = 10)]
    pub timeout: Duration,
}

let url = &Config::get::<Billing>().url;
```

A test changes one value by its key. The name and the type are checked:

```rust
Config::set("services.billing.url", "http://localhost:4000")?;
```

## Decisions

- A value is read with `Config::get::<Billing>().url`. A wrong name does not compile, and the type is the one of the field.
- `#[section]` registers the struct when it compiles, and only the crates that the application uses are in the list.
- `#[env("NAME")]` reads a variable into a field. Its options are `default = ...`, `required`, `separator = ","` for a list, and `seconds`, `minutes` or `millis` for a `Duration` written as a number.
- A field without `#[env]` may have `#[default(value)]`, a fixed value, or be another struct with `#[section(nested)]`.
- A config with code, as a map of disks, is a function with `#[config]` that returns the struct. Inside it, `env("NAME", default)` reads a variable.
- The type of `env()` comes from the default: `env("PORT", 3000)` is a number, and `env("SENTRY_DSN", None)` is an `Option<String>`. A `String` default keeps the text.
- A value that does not convert, as `abc` for a number, takes the default, and the boot lists it.
- `Config::load()` is what the boot runs. It reads every section, and stops the application with all the problems at once, only with the names:

  ```text
  the environment is invalid:
    - `APP_DEBUG` must be `true` or `false`
    - `BILLING_API_KEY` is required, but is not set
  ```

- `Config::get()` never fails. Before the boot, as in a unit test, a missing or wrong value takes its default.
- The keys of `Config::set()` use the names of the fields, in `snake_case`: `services.billing.api_key`. A wrong name answers with the names that exist, and a value with another type is refused. Nothing changes then.
- `Config::set()` takes a whole section, a whole map, an entry of a map or one field. `push()` and `delete()` work the same way, and `delete()` refuses a field that the section requires.
- A config has only data. A function, as the `lock` of a cron or the formatters of the logger, is a method of each package, called in the code of the boot.
- The lists of services, commands and providers come from the attribute of each one, as `#[service]`. `directories`, `templates` and `environments` are the section `rc`, which the boot fills.
- The section `app` has `name`, `environment`, `debug`, `url`, `locale`, `key`, `previous_keys`, `version`, `description`, `source`, `documentation` and `prettify_exception`. `environment` is an `Environment`, with `is_local()`, `is_test()`, `is_development()` and `is_production()`, and accepts any name. `debug` is `false` without `APP_DEBUG`, so a server that forgot it does not show the details of errors (approved on 2026-12-24).
- The environment comes from `--env`, then `APP_ENV`, then the `APP_ENV` written in `.env`, which the parser reads by its exact name.
- `Env::file()` gives the file of the environment, the one that `Env::load()` chose after it ran, for `key:generate` of `artisan` (added on 2026-12-27).
- The hidden `Env::is_loaded()` tells `core` that the environment was read, so a test keeps its `.env.test` and the `Config::set()` of a provider (added on 2026-12-30).
- `.env` files are read by a reader of Athenna. dotenvy, the usual crate, breaks a value with `$` and refuses spaces without quotes. The reader was checked on 900,000 random files and on the `.env` files of our projects. A variable that names itself, as `A=${A}`, stops after 16 levels.
- In the application, `#[athenna::main]` of `core` gives the variables of `.env` to the process before the runtime starts, without replacing the ones that it has, so the libraries that read it themselves, such as the AWS SDK, see them (done on 2026-12-30). In tests, `.env.test` stays inside Athenna, because changing the process is `unsafe` in Rust. `Env::set()` changes one variable in a test.
- `#[value("app.name")]` of [ioc](ioc.md) reads one value into a field. For it, `Section<T>` has `Default`, which is `Config::get::<T>()`, so a field of a service receives a section; and the hidden `__private::value_or()` reads one value by its key, with its type.
- `App.previous_keys`, from `APP_PREVIOUS_KEYS` separated by commas, as Laravel has. Added with `crypt` on 2026-12-24.

## Security

- No message has the value of a variable or of a config, only its name and what was expected. The errors of serde, which have the value, are rewritten.
- `Secret` prints as `***` everywhere. Only the store of `Config` keeps the real value in JSON, so `set()` changes one field without losing the secrets of the others, and that JSON never leaves it.
- A variable that is already in the process stays, unless `OVERRIDE_ENV` is `true`. So a variable of the server beats the file.
- `link_section`, which linkme writes to register the sections, is the only attribute that Rust counts as `unsafe` here. It is allowed only on the statics of `athenna-config` itself.

## Performance and memory

- A section is read once and shared.

## Parts

1. **Done:** the reader of `.env`, `Env`, `env()`, `#[section]`, `#[config]`, `Config` and the sections `app` and `rc`.
