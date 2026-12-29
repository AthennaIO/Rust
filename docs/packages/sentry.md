# sentry

> Report errors to Sentry.

- Crate: `athenna-sentry`
- Candidates in Rust: sentry
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md)

## Decisions

- It is a provider with a config.
- From `logger` (2026-12-24): a layer of `tracing` goes to `Log::add_layer()` in its `register()`, because `LoggerProvider` installs the one subscriber.

## Security

- The same rules of `logger` about secrets are valid here.

## Performance and memory

- Errors are sent in the background.
