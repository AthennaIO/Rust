//! Two commands of the project with the same name. Its own binary, because the list of
//! commands is the one of the program.

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;

/// The first.
#[command("send")]
struct SendOne;

impl Command for SendOne {
    async fn handle(&mut self) -> Result<()> {
        Ok(())
    }
}

/// The second.
#[command("send")]
struct SendTwo;

impl Command for SendTwo {
    async fn handle(&mut self) -> Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn two_commands_of_the_project_with_the_same_name_fail() {
    let error = Artisan::call("send").await.unwrap_err();

    assert_eq!(
        error.to_string(),
        "two commands are named `send`: `duplicated::SendOne` and `duplicated::SendTwo`"
    );
}
