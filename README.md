# Athenna for Rust

> The Athenna Framework, in Rust. One repository, one crate per package.

**Status:** the structure is ready and no package was implemented yet. See the [order of work](docs/packages/README.md).

## Installation

Each package is its own crate, so a project installs only what it uses:

```toml
[dependencies]
athenna-http = "0.1"
athenna-database = "0.1"
```

Or use the `athenna` crate, which gathers them. Each package is a feature, and only the enabled ones are compiled:

```toml
[dependencies]
athenna = { version = "0.1", features = ["http", "database"] }
```

The crates will be published on [crates.io](https://crates.io). Nothing was published yet.

## Repository

| Path | What it has |
| --- | --- |
| `crates/` | One crate per package, plus `athenna`, which gathers all of them |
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
