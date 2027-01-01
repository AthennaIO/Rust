# logger

> Write logs to one or more channels, in different formats.

- Crate: `athenna-logger`
- In Rust: tracing and tracing-subscriber for the spans and the logs of other crates, regex to hide the query of URLs, opentelemetry (the API only) with the feature `otel`
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md)
- Guide: [Logging](../../crates/logger/guide/logging.md)

## Decisions

- The logger has `Log::info()` and the other 6 levels, `Log::create()`, `Log::channel()`, `Log::channel_or_vanilla()`, `Log::vanilla()`, `Log::standalone()` and `Log::config()`. `channel()`, `vanilla()` and `standalone()` return a `Result`, so they need `?`.
- The options of `Log::config()` are methods of the logger, with their types: `Log::config().level(Level::Trace).formatter("json")`. With a formatter that does not exist, the logger keeps what it had and the error goes to the terminal.
- A log is a text or anything that serde writes as JSON. The fields of an object go at the top of the JSON line.
- `Log::` writes directly to the channels. It does not emit `tracing` events, because a call site of `tracing` cannot have fields that change on each call.
- The fields of the spans of `tracing` around a log go in its `context`. `LogLayer` also writes the events of the other crates, as `sqlx` and `h2`, and the logs of the crate `log`, as the ones of `rustls`, in the default channel, filtered by `LOG_LEVEL` (`info` by default, `info,sqlx=warn` for each crate, as Laravel for Rust).
- A span of `info` and above always keeps its fields, as the one of each request, whatever `LOG_LEVEL` says. A span of `debug` or `trace`, as the ones of `h2`, passes `LOG_LEVEL` like an event. What does not pass is not created, so the layers of `Log::add_layer()` do not receive it either.
- A text goes through `Color::apply()`, so `({yellow,bold} text)` is painted. An object is never painted, and the `json` formatter of a file or a webhook writes the text without the colors.
- `LoggerProvider` owns the subscriber of `tracing`: it installs `LogLayer` and the layers of `Log::add_layer()` in its `boot()`. The `otel` package adds its layer in its `register()`.
- The JSON of each log has `location`, the line of code that wrote it.
- Drivers: `console`, `file`, `stack`, `null`, and `otel`, `slack`, `discord` and `telegram`, each behind its feature. Loki receives the logs through OpenTelemetry (decided on 2026-12-24). Telegram uses its HTTP API.
- OpenTelemetry for Rust has no global provider of logs, so the `otel` package gives its provider to `OtelDriver::set_provider()`. Before that, the `otel` channel writes nothing.
- A stack may use a channel of the framework that is not configured, as `application`, so an application logs with no configuration.
- Every channel of the configuration is built when the application starts, so a driver or a formatter that does not exist, a stack with a channel that is not configured or with itself, and a `LOG_LEVEL` with a level that does not exist stop it.
- There is no `Log::fake()` (decided on 2026-12-24): a test changes the channels with `Config::set()`, or uses a driver that keeps the messages.

## Security

- The value of each field whose name ends with a name of `logging.hidden` is written as `***`, without a difference of case and at any depth: a text, a number or a list, while an object is looked into. The same names are hidden inside any text when they are written as `name=value`, as in the query of a URL or a form, and the password of a URL too.
- The list is `hidden` in the configuration, under `channels`, so a project adds or removes names (decided on 2026-12-24): `password`, `secret`, `token`, `api_key`, `apikey`, `api-key`, `authorization`, `cookie`, `signature`, `secret_key`, `private_key` and `access_key`. The last three names were added on 2026-12-25.
- The values are hidden once, before the formatter, so the formatters and the drivers of a project, and OpenTelemetry, never see them. The headers and the bodies of `request`, the fields of `Log::create()`, the fields of the spans and the `details` and `other_infos` of an `Exception` follow the same rule.
- A `Secret<T>` is always `***`. The URL of a webhook and the token of Telegram are `Secret`, and a failed request writes the driver and the status, never the URL.
- The formatters of text write a new line as `\n`, so a log cannot write a false line.
- The keys of the JSON are in `snake_case` (decided on 2027-01-01): `trace_id` and `span_id` in every log, and `status_code` in the one of a request. In Node.js they are `traceId`, `spanId` and `statusCode`.
- A field of the log never replaces `level`, `date`, `timestamp`, `pid`, `hostname`, `trace_id` or `span_id`.
- A level that does not exist, as `warning`, is an error of the configuration.
- A text formatter writes a new line as `\n` and the other control characters as `\u{..}`, so a value of a request cannot write a false log. Only a color, as `ESC[1;33m`, goes to the terminal: a sequence that moves the cursor or erases a line is escaped.

## Performance and memory

- A log never waits: the terminal is written at once, and each file and the webhooks have a thread of their own, with a queue of 10,000 lines for each file and 1,000 logs for the webhooks. When a queue is full, the log is lost and counted, and the next one says how many were lost. `Log::flush()` waits for them, and `LoggerProvider` calls it when the application stops.
- The channels are built once for each configuration, and not on each log. A logger with options of its own is kept too, up to 256 of them.
- The level is checked before the log is written as JSON, so a `trace` that no channel writes costs almost nothing.
- Each thread keeps a copy of the channels and of `LOG_LEVEL` while the configuration does not change, so a log takes no lock. First reference, from two runs of 10 million calls on an M1 Pro with 8 threads, for each call: about 20 ns for an event of `tracing` that `LOG_LEVEL` filters, 25 ns for a log of the crate `log`, 55 ns for a `Log::debug()` below the level of its channel and 245 ns for a `Log::info()` to `null`. With one copy shared by all the threads, each of them cost about 4 µs. Measure again before comparing.
- Logs written at the same time to a new file are all kept.
- A driver or a formatter that panics loses its log, and never the code that wrote it. A closed terminal loses the log without stopping the application.
- A log written inside a driver, and the events of the HTTP client of a webhook, are not logged again, so a log never sends itself forever.

## Comes with other packages

- `http`: a span for each request, with its id, method, path and route, and the `RequestLog` of each request for the `request` formatter.
- `cron` and `queue`: a span for each task.
- `otel`: the provider and the exporter of the logs, and its layer of `tracing`.
- `core`: `Log::fatal()` of an error that stops the application, and of a panic (done on 2026-12-30).
