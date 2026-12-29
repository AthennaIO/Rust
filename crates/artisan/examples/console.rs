//! A console application with a few commands. Run it with:
//!
//! ```shell
//! cargo run -p athenna-artisan --example console -- hello Ana
//! ```
//!
//! The tests of `TestCommand` and `Artisan::call_in_child()` run it in another process.

use std::process::ExitCode;

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;

/// Do nothing.
#[command("simple")]
struct Simple;

impl Command for Simple {
    async fn handle(&mut self) -> Result<()> {
        Ok(())
    }
}

/// Greet somebody.
#[command("hello")]
struct Hello {
    /// Who to greet.
    #[argument]
    name: String,
}

impl Command for Hello {
    async fn handle(&mut self) -> Result<()> {
        self.logger.info(format!("Hello, {}!", self.name));

        Ok(())
    }
}

/// Write to stdout and to stderr, or fail.
#[command("plugin")]
struct Plugin {
    /// Fail with an error.
    #[opt]
    throw: bool,
}

impl Command for Plugin {
    async fn handle(&mut self) -> Result<()> {
        if self.throw {
            return Err(Exception::new("This is a test error"));
        }

        println!("Hello stdout world!");
        eprintln!("Hello stderr world!");

        Ok(())
    }
}

/// Ask for a name and a role.
#[command("ask")]
struct Ask;

impl Command for Ask {
    async fn handle(&mut self) -> Result<()> {
        let name = self.prompt.input("What is your name?").await?;
        let admin = self
            .prompt
            .confirm("Is it an admin?")
            .default(false)
            .await?;

        self.logger
            .success(format!("{name} created (admin: {admin})"));

        Ok(())
    }
}

/// Show the environment of the application.
#[command("environment")]
struct Environment;

impl Command for Environment {
    async fn handle(&mut self) -> Result<()> {
        let environment: String = athenna_config::env("APP_ENV", "none");
        let greeting: String = athenna_config::env("GREETING", "none");

        self.logger.info(format!("{environment} {greeting}"));

        Ok(())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    Artisan::parse(std::env::args()).await
}
