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

- From `core` (2026-12-30): the tasks on AWS Lambda, triggered by a schedule of EventBridge that runs the tasks that are due, as `Ignite::new().cron().aws_lambda()`. Node.js only ran HTTP on Lambda, so it is new.
- With two copies of the application running, should only one execute the task?
