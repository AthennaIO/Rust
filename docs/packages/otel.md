# otel

> Send traces, metrics and logs with OpenTelemetry.

- Crate: `athenna-otel`
- Candidates in Rust: opentelemetry, tracing-opentelemetry
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md)
- Optional: [http](http.md)

## Decisions

- It listens to the `tracing` spans of the other packages, so there is nothing to patch.
- `Otel::set_current_context_value()` keeps the value in a task-local.
- From `logger` (2026-12-24): its provider of logs goes to `OtelDriver::set_provider()`, and its layer of `tracing` to `Log::add_layer()` in its `register()`, because `LoggerProvider` installs the one subscriber in its `boot()`. The layer receives the events that pass `LOG_LEVEL` and the spans of `info` and above.

## To decide in the plan

- From `logger` (2026-12-24): the threads of the exporter write `tracing` events of their own, which go to the default channel, and through the `otel` channel back to the exporter. The logger only ignores what happens inside its own drivers and threads, so either it offers a public guard for the threads of the exporter, or `LOG_LEVEL` leaves out `opentelemetry` by default.

## Security

- The same rules of `logger` about secrets are valid here.
