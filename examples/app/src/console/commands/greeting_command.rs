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
