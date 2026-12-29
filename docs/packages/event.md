# event

> Emit events and run their listeners, in memory or through a queue.

- Crate: `athenna-event`
- Candidates in Rust: tokio, `athenna-queue`
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md), [logger](logger.md), [queue](queue.md)

## Decisions

- An event is a struct, so the emitter and the listener agree on the data.
- There is an `Event::fake()` with its assertions, because our tests use them.

## Performance and memory

- A listener that fails or is slow does not hold who emitted the event, and shutdown waits for it.

## To decide in the plan

- From the plan of `test`, on 2026-12-24: a fake of the events, with asserts of the events emitted. It goes behind the feature `testing`, which `athenna-test` turns on.
