//! The command `list`.

use athenna_common::{Color, Result};

use crate::{Artisan, Command, command};

/// List all commands available of the alias.
#[command("list")]
pub struct ListCommand {
    /// The group of the commands, as `make`.
    #[argument]
    alias: String,
}

impl Command for ListCommand {
    async fn handle(&mut self) -> Result<()> {
        let commands = Artisan::commands_info(&self.alias)?;
        let title = format!("[ LISTING {} ]", self.alias.to_uppercase());

        self.logger
            .simple(format!("{}\n", Color::green().bold().paint(title)));
        self.logger
            .column(commands)
            .columns(["COMMAND", "DESCRIPTION"])
            .render();

        Ok(())
    }
}
