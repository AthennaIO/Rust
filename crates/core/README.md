# athenna-core

> Boot an application and its providers.

Part of the [Athenna Framework](https://athenna.io). `#[athenna::main]` prepares the process
and starts Tokio, and `Ignite` starts the application: it checks the configuration, calls the
route files, boots the providers one at a time, runs the console or the HTTP server, and
shuts the providers down in the reverse order at Ctrl+C or SIGTERM.

```rust
use athenna::prelude::*;

#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().console().await // `./app serve`, `./app route:list`, and every command
}

#[routes]
pub fn http() {
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
}
```

`#[athenna::main]` reads `.env`, keeps the `src/lib.rs` of the package in the program, and
writes an error that stops the application with `Log::fatal()`. The feature `aws-lambda` runs
the same routes on AWS Lambda, with `Ignite::new().http_server().aws_lambda()`.

## Installation

Install only this crate:

```toml
[dependencies]
athenna-core = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["core", "http"] }
```
