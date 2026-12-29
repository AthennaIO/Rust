//! A route with a mistake stops the program. Its own binary, because the list of commands
//! is the one of the program.

use athenna_artisan::__private::run;
use athenna_artisan::prelude::*;

#[tokio::test]
async fn a_route_with_a_mistake_stops_the_program() {
    Artisan::route("greet", async |_| Ok(())).argument("<name", "Who to greet.");

    let error = Artisan::call("list").await.unwrap_err();

    assert_eq!(error.code, "E_INVALID_ROUTE");
    assert_eq!(
        error.to_string(),
        "the route `greet` is not valid: `<name` is not an argument: write `<name>`, `[name]` or `<name...>`"
    );

    let code = run(
        vec!["app".to_string(), "list".to_string()],
        None,
        None,
        Box::new(std::io::sink()),
        Box::new(std::io::sink()),
    )
    .await;

    assert_eq!(code, 1);
}
