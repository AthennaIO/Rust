# mcp

> Create MCP servers.

- Crate: `athenna-mcp`
- Candidates in Rust: rmcp
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md), [http](http.md)

## Decisions

- A tool is declared with `#[tool]`, and the schema of its arguments comes from a struct.

## Security

- Every tool passes through the same authentication and validation as a route.

## Performance and memory

- Sessions have a limit and an end.

## To decide in the plan

- From `validator` (decided on 2026-12-26): the schema of the arguments of a tool comes from `#[derive(Validate)]`, which also validates them, and the schema of its result from `#[derive(Schema)]`. Both implement `JsonSchema` of schemars, which rmcp reads.
