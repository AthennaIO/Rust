# resource

> Shape the data that leaves the application.

- Crate: `athenna-resource`
- Candidates in Rust: serde
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md)

## Decisions

- A struct with `From<User>` already does this job, and hides a field by not having it.

## Security

- A model is never sent directly, so a new column does not leak by accident.

## To decide in the plan

- Is the package needed, or only a recipe in the docs?
