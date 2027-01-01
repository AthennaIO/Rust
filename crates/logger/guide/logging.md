# Logging

> **TL;DR** Write logs with `Log`, and choose in the configuration where they go: the
> terminal, files, Slack, Discord, Telegram or OpenTelemetry. Writing never waits, and
> fields such as `password` and `token` always appear as `***`.

- [Introduction](#introduction)
- [Configuration](#configuration)
    - [Available Channel Drivers](#available-channel-drivers)
    - [Available Formatters](#available-formatters)
    - [Building Log Stacks](#building-log-stacks)
    - [Log Levels](#log-levels)
- [Writing Log Messages](#writing-log-messages)
    - [Contextual Information](#contextual-information)
    - [Writing to Specific Channels](#writing-to-specific-channels)
    - [Channels Without Configuration](#channels-without-configuration)
- [Hiding Values](#hiding-values)
- [Logs of Other Crates](#logs-of-other-crates)
- [Webhooks](#webhooks)
- [OpenTelemetry](#opentelemetry)
- [Creating Custom Drivers](#creating-custom-drivers)
- [Creating Custom Formatters](#creating-custom-formatters)
- [Testing](#testing)

## Introduction

To help you learn more about what is happening within your application, Athenna writes logs
to the terminal, to files and to services such as Slack. Each log goes to a channel, and each
channel has a driver, which decides where the log goes, and a formatter, which decides how
it is written.

A log never waits: the terminal is written at once, and a file or a webhook receives the log
from a thread of its own. The values of fields such as `password` and `token` are always
written as `***`.

## Configuration

The channels live in the `logging` section, `Logging`. `LOG_CHANNEL` chooses the default
channel, `stack` when it is not set. Return the section from a `#[config]` function to create
your own channels:

```rust standalone_crate
use athenna::prelude::*;

#[config]
fn logging() -> Logging {
    Logging {
        channels: Logging::channels([
            ("stack", Channel::stack(["application", "file"])),
            ("application", Channel::console().level(Level::Debug).formatter("simple")),
            ("file", Channel::file("storage/logs/athenna.log").formatter("json")),
        ]),
        hidden: Logging::hidden([
            "password", "secret", "token", "api_key", "apikey", "api-key", "authorization",
            "cookie", "signature", "secret_key", "private_key", "access_key",
        ]),
        ..Logging::default()
    }
}

assert_eq!(Config::get::<Logging>().default, "stack");
```

A channel that is not in `channels` uses the built-in channel with the same
name, so an application logs to the terminal with no configuration at all:

| Channel | What it is |
| --- | --- |
| `stack` and `default` | A stack of `application` |
| `application` | `console`, with `simple`, from `trace` |
| `console` | `console`, with `cli`, from `trace` |
| `file` | `file` in `Path::logs("athenna.log")`, with `simple`, from `trace` |
| `request` | `console`, with `request`, from `trace` |
| `exception` | `console` in `stderr`, with `none`, from `trace` |
| `cronjob`, `queue` and `worker` | `console`, with `json`, from `trace` |
| `discard` | `null` |

### Available Channel Drivers

| Driver | Where the logs go |
| --- | --- |
| `console` | The terminal: `stdout`, and `stderr` for `error` and `fatal` |
| `file` | The end of a file, created with its folders when it does not exist |
| `stack` | Every channel of a list |
| `null` | Nowhere |
| `otel` | The logs of OpenTelemetry, with the feature `otel` |
| `slack`, `discord` and `telegram` | A webhook, each with the feature of its name |

Each driver starts its channel, as `Channel::console()`, `Channel::file(path)` or
`Channel::slack(url)`, and the options come after it:

| Option | What it does |
| --- | --- |
| `.level(Level::Warn)` | The lowest level that the channel writes, `info` when it has none |
| `.formatter("json")` | The formatter, `none` when it has none |
| `.stream(Stream::Stderr)` | Where `console` writes every level |
| `.clean()` | Removes the colors |
| `.as_json()` | Makes `request` write one JSON line |
| `.without_parsers()` | Makes `none` write the message as it is |
| `.custom_emoji("🚀")` | The emoji of `message` |

### Available Formatters

| Formatter | What it writes |
| --- | --- |
| `cli` | `[  info  ] Order shipped` |
| `simple` | `[INFO] - 2026-12-24 13:05:07 - (4120) Order shipped`, with the time in UTC |
| `message` | `ℹ - (4120) - (web-1): Order shipped` |
| `json` | One JSON line, with `level`, `msg`, `date`, `timestamp`, `pid`, `hostname`, `trace_id`, `span_id` and `location`, then the fields of the log |
| `request` | ` POST  201  /orders - 2026-12-24T13:05:07.120Z - 12ms`, or one JSON line with `.as_json()` |
| `none` | The message alone |

The formatters of text write a new line of a message as `\n`, so a message cannot write a
false log in the next line. The `file` driver and the webhooks always remove the colors.

### Building Log Stacks

The `stack` driver sends each log to a list of channels. Its options, such as its formatter,
replace the ones of each of its channels:

```rust standalone_crate
use athenna::prelude::*;

#[config]
fn logging() -> Logging {
    Logging {
        channels: Logging::channels([
            ("stack", Channel::stack(["application", "file"])),
            ("request", Channel::stack(["application", "file"]).formatter("request").as_json()),
            ("file", Channel::file("storage/logs/athenna.log").formatter("json")),
        ]),
        ..Logging::default()
    }
}
#
# Log::info("To the terminal and to the file");
```

When the application starts, every channel is built, so a driver or a formatter that does not
exist, or a stack with a channel that is not configured, stops it with a `LoggerError`.

### Log Levels

The levels, from the lowest to the highest, are `trace`,
`debug`, `info`, `success`, `warn`, `error` and `fatal`. A channel writes the logs of its level
and above, so a channel of `Level::Warn` writes `warn`, `error` and `fatal`.

## Writing Log Messages

You may write a log with the methods of `Log`, one for each level:

```rust
# use athenna::prelude::*;
Log::trace("Each step of the code");
Log::debug("What helps to find a problem");
Log::info("Order shipped");
Log::success("Payment approved");
Log::warn("The stock is low");
Log::error("The payment failed");
Log::fatal("The database is down");
```

A log may be a text, or anything that serde writes as JSON. A text may paint its parts, as
`Color::apply()` does: `"Run ({yellow,bold} cargo test) again"`. The fields of an object go at the
top of the JSON line, and they never replace `level`, `date`, `timestamp`, `pid`,
`hostname`, `trace_id` or `span_id`:

```rust
# use athenna::prelude::*;
Log::info(json!({ "msg": "Order shipped", "order": 7, "items": 3 }));
```

An `Exception` goes in a field, with everything that helps to find the problem:

```rust
# use athenna::prelude::*;
let error = Exception::new("the payment failed").status(402);

Log::error(json!({ "msg": "Checkout failed", "error": error.to_log() }));
```

### Contextual Information

`Log::create()` returns a `Logger` with fields that each of its logs has in its JSON, such as
the name of the service. A `Logger` is cheap to clone, so a service may keep one:

```rust
# use athenna::prelude::*;
let log = Log::create(json!({ "namespace": "Orders" }));

log.info("Order shipped");
log.warn(json!({ "msg": "Order late", "order": 7 }));
```

The fields of the spans of [`tracing`](https://docs.rs/tracing) around a log go in its
`context`. The `http` package opens a span for each request, with its id, so every log of a
request has it. You may open your own, with `tracing` in your `Cargo.toml`:

```rust
# use athenna::prelude::*;
let span = tracing::info_span!("import", file = "orders.csv");
let _inside = span.enter();

Log::info("Imported"); // "context": { "file": "orders.csv" }
```

### Writing to Specific Channels

`Log::channel()` writes to a channel of the configuration. It fails when the channel is not
there, so it needs `?`:

```rust no_run
# use athenna::prelude::*;
# fn main() -> Result<(), LoggerError> {
Log::channel("audit")?.info("The plan of the company changed");
# Ok(())
# }
```

`Log::channel_or_vanilla()` never fails: without the channel in the configuration, it uses the
built-in channel with that name, or the `console`:

```rust
# use athenna::prelude::*;
Log::channel_or_vanilla("exception").error("It failed");
```

A logger may replace options of its channel, and of each channel of a `stack`. The default
one, and the channels of the configuration, keep theirs:

```rust
# use athenna::prelude::*;
Log::config().level(Level::Trace).formatter("json").trace("Written, whatever the level of the channel");
Log::channel_or_vanilla("exception").clean().error("Without colors");
```

| Method | Option |
|---|---|
| `.level(Level::Trace)` | The lowest level that it writes |
| `.formatter("json")` | The formatter |
| `.stream(Stream::Stderr)` | One stream of the terminal for every level |
| `.as_json()`, `.without_parsers()`, `.custom_emoji("📦")` | The options of the `message` formatter |
| `.clean()` | Without colors |
| `.username("Athenna")`, `.parse_mode("HTML")` | The options of the `discord` and `telegram` drivers |
| `.option("region", "sa-east-1")` | An option of a driver of your own |

### Channels Without Configuration

`Log::vanilla()` writes to a channel that is not in the configuration, which is built at once,
and `Log::standalone()` does the same without the fields of `Log::create()`:

```rust
# use athenna::prelude::*;
# fn main() -> Result<(), LoggerError> {
let log = Log::vanilla(Channel::console().level(Level::Trace).formatter("cli"))?;

log.trace("Each step");
# Ok(())
# }
```

## Hiding Values

The value of a field whose name ends with a name of `logging.hidden` is written as `***`,
without a difference of case and at any depth: `password`, `user_password` and
`accessToken` are hidden. A text, a number or a list is hidden, and an object is looked into.
The same names are hidden inside any text when they are written as `name=value`, as in the
query of a URL or a form, and so is the password of a URL:

```rust
# use athenna::prelude::*;
Log::info(json!({
    "msg": "Signed in",
    "user": { "name": "Ana", "password": "p4ss" },   // "password": "***"
    "headers": { "authorization": "Bearer t0k3n" },  // "authorization": "***"
    "url": "https://example.com/hook?token=t0k3n",   // "?token=***"
}));
```

The list is `hidden` in the configuration, under `channels`, so you may add or remove names. A
`Secret<T>` is written as `***` even without them:

```rust standalone_crate
use athenna::prelude::*;

#[config]
fn logging() -> Logging {
    Logging {
        channels: Logging::channels([("stack", Channel::console())]),
        hidden: Logging::hidden([
            "password", "secret", "token", "api_key", "apikey", "api-key", "authorization",
            "cookie", "signature", "secret_key", "private_key", "access_key", "document",
        ]),
        ..Logging::default()
    }
}
#
# assert!(Config::get::<Logging>().hidden.contains(&"document".to_string()));
```

Without `hidden` in the configuration, the list is the one of the example, without `document`.

## Logs of Other Crates

Crates such as `sqlx` and `h2` write their logs with `tracing`, and others, such as `rustls`,
with the crate `log`. Athenna writes both in the default channel, at their own level, with the
crate in `target`. `LOG_LEVEL` chooses which ones are written, `info` when it is not set, and
may choose a level for each crate:

```ini
LOG_LEVEL="info,sqlx=warn"
```

`LOG_LEVEL` only filters the logs of other crates: the logs of `Log` use the level of each
channel. A span of `info` and above always keeps its fields for the logs inside it, and one of
`debug` or `trace`, as the ones of `h2`, only when `LOG_LEVEL` lets it pass. A level that does
not exist, as `warning`, stops the application when it starts.

## Webhooks

The `slack`, `discord` and `telegram` drivers send each log to a webhook. Turn on the feature of
the driver, and keep the URL or the token in the `.env` file, because it is the secret of the
webhook:

```rust standalone_crate
use athenna::prelude::*;

#[config]
fn logging() -> Logging {
    Logging {
        channels: Logging::channels([
            ("stack", Channel::stack(["application", "slack"])),
            ("slack", Channel::slack(env("SLACK_URL", "")).level(Level::Error)),
            ("discord", Channel::discord(env("DISCORD_URL", "")).username("Athenna")),
            (
                "telegram",
                Channel::telegram(env("TELEGRAM_TOKEN", ""), env("TELEGRAM_CHAT_ID", ""))
                    .parse_mode("HTML"),
            ),
        ]),
        ..Logging::default()
    }
}
#
# assert_eq!(Config::get::<Logging>().channels["slack"].driver, "slack");
```

A variable missing from the `.env` file leaves the option out, so the channel fails with
`LoggerError::MissingOption` when it is used, never posting to an empty URL. A URL written in
the code is a `String` too: `Channel::slack("https://hooks.slack.com/...".into())`.

A log to a webhook is sent by a thread of the logger, so it never makes a request wait. When a
webhook fails, Athenna writes one line in `stderr`, with the driver and the status, never the
URL or the token. `Log::flush()` waits for the logs that were not sent yet, and the application
calls it when it stops.

## OpenTelemetry

With the feature `otel`, the `otel` driver sends each log to the logs of OpenTelemetry, with the
ids of the trace and of the span, which the JSON of each log also has in `trace_id` and
`span_id`. The `otel` package creates the provider and the exporter, as to Grafana or Loki, and
gives it to `OtelDriver::set_provider()`. Before that, the channel writes nothing.

## Creating Custom Drivers

A driver implements `Driver`, and `DriverFactory::create_driver()` registers it by its name.
The function receives the channel, so the driver may use its options and its formatter:

```rust
# use athenna::prelude::*;
struct Papertrail {
    channel: Channel,
}

impl Driver for Papertrail {
    fn transport(&self, message: &Message) {
        let line = self.channel.format(message, true);
        let host = self.channel.read_option::<String>("host");

        // Send the line to the host, from a thread of the driver.
    }
}

DriverFactory::create_driver("papertrail", |channel| Papertrail { channel })?;

let channel = Channel::new("papertrail").option("host", "logs.example.com");
# Ok::<(), LoggerError>(())
```

`transport()` only receives the logs of the level of the channel, with the values of
`logging.hidden` already hidden. It must not block: a driver that sends the logs over the
network hands them to a thread of its own.

## Creating Custom Formatters

A formatter implements `Formatter`, and `FormatterFactory::create_formatter()` registers it by
its name:

```rust
# use athenna::prelude::*;
struct Short;

impl Formatter for Short {
    fn format(&self, message: &Message, config: &FormatterConfig) -> String {
        config.clean(format!("{} {}", message.level().simple(), message.text()))
    }
}

FormatterFactory::create_formatter("short", Short)?;

Log::vanilla(Channel::console().formatter("short"))?.info("Order shipped");
# Ok::<(), LoggerError>(())
```

`Message` has what a formatter needs: `level()`, `text()`, `value()`, `context()`,
`location()`, `date()`, `timestamp()`, `pid()`, `hostname()`, `trace_id()` and `span_id()`,
and `to_json()` with the JSON of the `json` formatter. A formatter that panics writes the
message as it is, with the reason.

## Testing

A test may change the channels with `Config::set()`, as to send the logs nowhere:

```rust no_run
# use athenna::prelude::*;
# fn main() -> Result<(), ConfigError> {
Config::set("logging.channels.stack", Channel::null())?;

Log::info("Not written anywhere");
# Ok(())
# }
```

To check what a code logs, write a driver that keeps the messages, as in
[Creating Custom Drivers](#creating-custom-drivers), and point the channel to it.
