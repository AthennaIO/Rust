# athenna

> The Athenna Framework: every package behind one dependency.

## Installation

Each package is a Cargo feature, and only the ones you enable are compiled:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["http", "database"] }
```

Every package can also be installed alone, as `athenna-http` or `athenna-database`.
