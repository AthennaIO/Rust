# queue

> Send jobs to a queue and process them with workers.

- Crate: `athenna-queue`
- Candidates in Rust: sqlx, aws-sdk-sqs
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md), [logger](logger.md)
- Optional: [database](database.md)

## Decisions

- A job is a struct with a type.
- A worker is declared with `#[worker]`.
- A worker that returns without an error confirms the job by itself.

## Security

- The data of a job can be old or invalid. It goes to the dead letter queue and does not stop the worker.

## Performance and memory

- Several workers run in one process, with a limit for each queue.
- PostgreSQL can wake a worker when a job arrives, instead of asking all the time.

## To decide in the plan

- From `core` (2026-12-30): a worker on AWS Lambda, triggered by the messages of SQS, as `Ignite::new().worker().aws_lambda()`. Node.js only ran HTTP on Lambda, so it is new. Its worker polls SQS today.
- Is automatic confirmation welcome in our projects?
- From the plan of `test`, on 2026-12-24: a fake of `Queue`, with asserts of the jobs pushed. It goes behind the feature `testing`, which `athenna-test` turns on.
