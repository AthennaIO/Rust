# cron

> Run tasks at fixed times.

- Crate: `athenna-cron`
- Candidates in Rust: croner or cron
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md), [logger](logger.md)

## Decisions

- A task is declared with `#[scheduler]`.
- The time zone is always written.

## Performance and memory

- A task that is still running is not started again, unless the project asks for it.

## To decide in the plan

- With two copies of the application running, should only one execute the task?
