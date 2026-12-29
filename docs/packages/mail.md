# mail

> Send emails.

- Crate: `athenna-mail`
- Candidates in Rust: lettre, aws-sdk-sesv2
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md)
- Optional: [view](view.md)

## Security

- Addresses and subjects refuse line breaks.

## To decide in the plan

- Do we need this package now, or only when a project asks for it?
- From the plan of `test`, on 2026-12-24: a fake of `Mail`, with asserts of the messages sent. It goes behind the feature `testing`, which `athenna-test` turns on.
- From `view` (approved on 2026-12-26): the views of an email are `.edge` files rendered by the view.
