# Athenna

> One Rust framework for APIs, sites, command line tools, serverless functions and more.

The documentation is at [rust.athenna.io](https://rust.athenna.io). Athenna is under
development: nothing was published on [crates.io](https://crates.io) yet.

## Installation

```shell
cargo add athenna-framework
```

It comes with configuration, services, logs and a console. Every other package is a feature,
and only the ones that you ask for are compiled:

```shell
cargo add athenna-framework --features http,validator
```

The [installation page](crates/core/guide/installation.md) goes from an empty folder to a
tested route.

## Repository

| Path | What it has |
| --- | --- |
| `crates/` | One crate per package, plus `athenna`, which gathers all of them |
| `guide/` | The menu of the guide. Each page is in the folder `guide` of its crate |
| `site/` | The website, which turns the guide into pages |
| `docs/packages/` | One sheet per package: what it does, its decisions, what to watch |
| `tools/inventory/` | Writes `inventory/`, out of Git: what the Node.js version has, to guide the port |
| `xtask/` | The checks of this repository |

Read [ARCHITECTURE.md](ARCHITECTURE.md) before writing code. It has the decisions that every package follows.

## Development

```shell
cargo install cargo-nextest --locked   # only once
cargo xtask check                      # everything CI runs
cargo xtask                            # list the other tasks
```

## License

[MIT](LICENSE.md)
