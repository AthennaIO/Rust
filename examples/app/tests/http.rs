//! The tests of a project, with `#[athenna::test]`.
#![allow(clippy::unwrap_used)]

use athenna::prelude::*;

#[athenna::test(http)]
async fn the_routes_answer_without_a_server() {
    TestRequest::new()
        .get("/health")
        .await
        .assert_status_code(200);
}

#[athenna::test(http)]
async fn the_test_runs_in_the_environment_of_http() {
    assert_eq!(Config::get::<athenna::config::Rc>().environments, ["http"]);
}

#[athenna::test]
fn a_unit_test_has_the_library_but_starts_nothing() {
    assert!(Artisan::has_command("greeting"));
    assert!(!Artisan::has_command("hello"));
}
