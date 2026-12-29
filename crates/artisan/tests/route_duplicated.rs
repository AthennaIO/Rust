//! A route with the name of a command of the project. Its own binary, because the list of
//! commands is the one of the program.

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;

/// Send the invoices.
#[command("send")]
struct Send;

impl Command for Send {
    async fn handle(&mut self) -> Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn a_route_with_the_name_of_a_command_fails() {
    Artisan::route("send", async |_| Ok(()));

    let error = Artisan::call("send").await.unwrap_err();

    assert_eq!(error.code, "E_DUPLICATED_COMMAND");
    assert_eq!(
        error.to_string(),
        "two commands are named `send`: `Artisan::route` and `route_duplicated::Send`"
    );
}
