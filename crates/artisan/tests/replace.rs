//! A command of the project with the name of one of Athenna. Its own binary, because the
//! list of commands is the one of the program.

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;

/// The `list` of the project.
#[command("list")]
struct List;

impl Command for List {
    async fn handle(&mut self) -> Result<()> {
        Err(Exception::new("the list of the project"))
    }
}

#[tokio::test]
async fn a_command_of_the_project_replaces_the_one_of_athenna() {
    let error = Artisan::call("list").await.unwrap_err();

    assert_eq!(error.to_string(), "the list of the project");
    assert_eq!(
        Artisan::commands_info("").unwrap()["list"],
        "The `list` of the project."
    );
}
