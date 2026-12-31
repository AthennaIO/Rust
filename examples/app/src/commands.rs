use athenna::prelude::*;

/// Show what the process received from `.env` and from `Cargo.toml`.
#[command("greeting", load_app)]
pub struct GreetingCommand {}

impl Command for GreetingCommand {
    async fn handle(&mut self) -> Result<()> {
        for name in ["GREETING", "APP_NAME", "APP_VERSION", "ATHENNA_VERSION"] {
            let value = std::env::var(name).unwrap_or_default();

            self.logger.info(format!("{name}={value}"));
        }

        Ok(())
    }
}

/// Fail, as a command whose work went wrong.
#[command("fail")]
pub struct FailCommand {}

impl Command for FailCommand {
    async fn handle(&mut self) -> Result<()> {
        Err(Exception::new("The command failed on purpose.").code("E_ON_PURPOSE"))
    }
}
