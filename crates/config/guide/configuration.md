# Configuration

> **TL;DR** Settings come from environment variables and a `.env` file, grouped in structs
> with `#[section]`. Read them with `Config::get()`: a misspelled field does not compile,
> and a missing variable stops the application when it starts, with every mistake listed
> at once.

- [Introduction](#introduction)
- [Environment Configuration](#environment-configuration)
    - [Determining the Current Environment](#determining-the-current-environment)
- [Accessing Configuration Values](#accessing-configuration-values)
- [Your Own Configuration Sections](#your-own-configuration-sections)
    - [Secrets](#secrets)
    - [Sections Built With Code](#sections-built-with-code)
    - [Reading One Variable](#reading-one-variable)
- [Checking the Configuration](#checking-the-configuration)
- [Debug Mode](#debug-mode)
- [Configuration in Tests](#configuration-in-tests)

## Introduction

Your application needs settings that differ between your machine and your servers, such as
the address of an API or the key that signs your cookies. Athenna reads them from
environment variables, and from a `.env` file at the root of your project.

The settings are grouped in sections, and each section is a struct. Your code reads its
fields, so a misspelled name is an error of the compiler, not a `None` in production:

```rust
use athenna::prelude::*;

let app = Config::get::<App>();

println!("{} runs at {}", app.name, app.url);
```

## Environment Configuration

When the application starts, Athenna reads the `.env` file at the root of your project. Its
variables join the ones of the process:

```shell
APP_NAME=Athenna
APP_URL=http://localhost:3000
BILLING_API_KEY=
```

When the environment has a name, the file is `.env.<environment>` instead, such as
`.env.test`. The name comes from the `--env` flag of the command, then from the variable
`APP_ENV`. `Env::file()` gives the path of the file of the environment:

```rust
# use athenna::prelude::*;
let file = Env::file();

assert!(file.to_string_lossy().contains(".env"));
```

> [!WARNING]
> Your `.env` file holds secrets, such as your `APP_KEY` and the password of your database,
> so don't commit it to source control.

### Determining the Current Environment

You may check the environment anywhere in your application:

```rust
# use athenna::prelude::*;
let environment = &Config::get::<App>().environment;

if environment.is_local() {
    println!("running on your machine");
}
```

`is_local()`, `is_development()`, `is_test()` and `is_production()` are available. Any name
is accepted, so you may compare with your own, such as `environment == "staging"`.

## Accessing Configuration Values

`Config::get()` returns a section. The first call builds it from the environment, and the
next ones share it, so reading a setting is cheap:

```rust
# use athenna::prelude::*;
let app = Config::get::<App>();

assert_eq!(app.locale, "en");
assert!(!app.debug);
```

Every application has the section `App`:

| Field | Variable | Default |
| --- | --- | --- |
| `name` | `APP_NAME` | `Athenna` |
| `environment` | `APP_ENV` | `production` |
| `debug` | `APP_DEBUG` | `false` |
| `url` | `APP_URL` | `http://localhost:3000` |
| `locale` | `APP_LOCALE` | `en` |
| `key` | `APP_KEY` | none |
| `previous_keys` | `APP_PREVIOUS_KEYS` | none |
| `version` | `APP_VERSION` | `1.0.0` |
| `description` | `APP_DESCRIPTION` | empty |
| `source` | `APP_SOURCE` | empty |
| `documentation` | `APP_DOCUMENTATION` | empty |
| `prettify_exception` | `LOG_PRETTY` | `true` |

## Your Own Configuration Sections

When your application talks to another service, give it a section of its own. Add
`#[section]` to a struct, and say where each field comes from with `#[env]`:

```rust standalone_crate
use athenna::prelude::*;
use std::time::Duration;

#[section("services.billing")]
pub struct Billing {
    #[env("BILLING_URL", default = "http://localhost:3300")]
    pub url: String,

    #[env("BILLING_API_KEY", required)]
    pub api_key: Secret<String>,

    #[env("BILLING_TIMEOUT", seconds, default = 10)]
    pub timeout: Duration,
}

let billing = Config::get::<Billing>();

assert_eq!(billing.timeout, Duration::from_secs(10));
```

The key, `services.billing`, is how [tests](#configuration-in-tests) and messages name the
section. Without it, the key is the name of the struct in `snake_case`.

Each field may have these options:

| Option | Means | Example |
| --- | --- | --- |
| `default = ..` | The value when the variable is missing or empty | `#[env("PORT", default = 3000)]` |
| `required` | A missing variable stops the application | `#[env("BILLING_API_KEY", required)]` |
| `separator = ","` | A list, written in one variable | `#[env("CORS_ORIGINS", separator = ",")]` |
| `seconds`, `minutes`, `millis` | A `Duration`, written as a number | `#[env("TIMEOUT", seconds, default = 10)]` |

A field without `default` takes the default of its type, such as an empty `String`. A field
may also have a fixed value with `#[default(3)]`, or the default of its type with
`#[default]`. A field without any attribute is another struct, marked with
`#[section(nested)]`:

```rust standalone_crate
# use athenna::prelude::*;
#[section("services.billing")]
pub struct Billing {
    #[env("BILLING_URL", default = "http://localhost:3300")]
    pub url: String,

    #[default(3)]
    pub retries: u32,

    pub limits: Limits,
}

#[section(nested)]
pub struct Limits {
    #[env("BILLING_PER_MINUTE", default = 60)]
    pub per_minute: u32,
}

assert_eq!(Config::get::<Billing>().limits.per_minute, 60);
```

### Secrets

Wrap a password or a key in `Secret`. It prints as `***` in logs, in errors and in
`{:?}`, and you read its value with `expose()`:

```rust standalone_crate
# use athenna::prelude::*;
#[section("services.billing")]
pub struct Billing {
    #[env("BILLING_API_KEY")]
    pub api_key: Option<Secret<String>>,
}

Env::set("BILLING_API_KEY", "sk_test_123");

let billing = Config::get::<Billing>();
let key = billing.api_key.as_ref().map(Secret::expose);

assert_eq!(key.map(String::as_str), Some("sk_test_123"));
assert_eq!(format!("{:?}", billing.api_key), "Some(***)");
```

### Sections Built With Code

Some sections need code, such as a map with an entry for each disk. Write a function that
returns the section, and add `#[config]` to it. The function reads its variables with
`env()`:

```rust standalone_crate
# use athenna::prelude::*;
use std::collections::BTreeMap;

#[section("storage")]
pub struct Storage {
    #[env("STORAGE_DISK", default = "local")]
    pub default: String,

    #[default]
    pub disks: BTreeMap<String, String>,
}

#[config]
fn storage() -> Storage {
    Storage {
        default: env("STORAGE_DISK", "local"),
        disks: BTreeMap::from([
            ("local".to_string(), env("STORAGE_ROOT", "storage/app")),
        ]),
    }
}

assert_eq!(Config::get::<Storage>().disks["local"], "storage/app");
```

### Reading One Variable

`env()` reads a variable with the type of its default. An empty or missing variable gives
the default, and `${NAME}` inside a value is replaced by the variable `NAME`:

```rust
# use athenna::prelude::*;
let port: u16 = env("PORT", 3000);
let dsn: Option<String> = env("SENTRY_DSN", None);

assert_eq!(port, 3000);
assert_eq!(dsn, None);
```

> [!NOTE]
> Prefer a section over `env()` in your code. A section is read once, checked when the
> application starts, and changed by key in tests.

## Checking the Configuration

`Config::get()` never fails: before the application starts, a missing variable takes its
default. When the application starts, `Config::load()` reads every section, and lists every
problem at once: a missing variable with `required`, a value that does not convert, and two
sections with the same key:

```rust standalone_crate,no_run
# use athenna::prelude::*;
#[section("services.billing")]
pub struct Billing {
    #[env("BILLING_API_KEY", required)]
    pub api_key: Secret<String>,
}

Config::load()?;
# Ok::<(), ConfigError>(())
```

The messages have the names of the variables and of the fields, never their values, so they
are safe to log.

## Debug Mode

`APP_DEBUG` decides how much an error tells. With `false`, the default, an error of the
server answers without its details, which go to the log. With `true`, the answer has the
details too, to help you on your machine.

> [!WARNING]
> Always set `APP_DEBUG` to `false` in production. Otherwise the details of your errors may
> reach your users.

## Configuration in Tests

In a test, you may change one value by its key. The key uses the names of the fields, and
the value must have the type of the field, so a typo fails at once:

```rust standalone_crate
# use athenna::prelude::*;
#[section("services.billing")]
pub struct Billing {
    #[env("BILLING_URL", default = "http://localhost:3300")]
    pub url: String,
}

Config::set("services.billing.url", "http://localhost:4000")?;

assert_eq!(Config::get::<Billing>().url, "http://localhost:4000");
assert!(Config::set("services.billing.urll", "http://localhost:4000").is_err());
assert!(Config::set("services.billing.url", 4000).is_err());
# Ok::<(), ConfigError>(())
```

`Env::set()` changes a variable for Athenna, and reads the sections again, while the process
keeps its own:

```rust
# use athenna::prelude::*;
Env::set("APP_NAME", "Billing");

assert_eq!(Config::get::<App>().name, "Billing");
```

These methods change the configuration too:

| Method | What it does |
| --- | --- |
| `Config::set(key, value)` | Changes a value, a whole section, or a whole map |
| `Config::safe_set(key, value)` | Changes a value only when it is empty |
| `Config::push(key, value)` | Adds a value to the end of a list |
| `Config::delete(key)` | Turns an `Option` into `None`, or removes an entry of a map |
| `Config::clear()` | Forgets every change, so the sections are read again |

Run your tests with `cargo nextest run`. Each test runs in its own process, so a change in
one test never reaches another.
