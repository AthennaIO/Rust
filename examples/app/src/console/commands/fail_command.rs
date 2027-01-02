use athenna::prelude::*;

/// Fail, as a command whose work went wrong.
#[command("fail")]
pub struct FailCommand {}

impl Command for FailCommand {
    async fn handle(&mut self) -> Result<()> {
        Err(Exception::new("The command failed on purpose.").code("E_ON_PURPOSE"))
    }
}
