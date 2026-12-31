# athenna-artisan

> Run the commands of an application.

Part of the [Athenna Framework](https://athenna.io). A command is a struct with
`#[command]`: its fields with `#[argument]` and `#[opt]` are what it reads from the terminal,
and their types say how. The help, the errors and the exit code come from them.

```rust
use athenna_artisan::prelude::*;
use athenna_common::prelude::*;

/// Greet somebody.
#[command("greet")]
struct Greet {
    /// Who to greet.
    #[argument]
    name: String,

    /// Write it in capital letters.
    #[opt(short = 'l')]
    loud: bool,
}

impl Command for Greet {
    async fn handle(&mut self) -> Result<()> {
        self.logger.success(format!("Hello, {}!", self.name));

        Ok(())
    }
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    Artisan::parse(std::env::args()).version(env!("CARGO_PKG_VERSION")).await
}
```

`greet Ana --loud` runs it, `greet --help` shows its help, and `Artisan::call("greet Ana")`
runs it from the code. In an application, [athenna-core](https://crates.io/crates/athenna-core)
reads the arguments instead, with `Ignite::new().console()`. A small command may be a function, with `Artisan::route()`, and the
feature `testing` brings `TestCommand::run()`, which runs a command in a test and checks
what it wrote.

## Installation

Install only this crate:

```toml
[dependencies]
athenna-artisan = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["artisan"] }
```

The big letters of `self.logger.rainbow()` use the font Standard of FIGlet: see
[LICENSE-FIGLET.md](LICENSE-FIGLET.md).
