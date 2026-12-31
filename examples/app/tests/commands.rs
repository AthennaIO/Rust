//! The program runs the commands of the arguments.
#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use support::{app, text};

#[test]
fn the_library_is_in_the_program_without_naming_it() {
    let output = app(&["--help"]).output().unwrap();
    let text = text(&output);

    for command in ["greeting", "fail", "hello", "serve", "route:list"] {
        assert!(text.contains(command), "no {command}: {text}");
    }
}

#[test]
fn the_variables_of_env_and_of_cargo_reach_the_process() {
    let output = app(&["greeting"]).output().unwrap();
    let text = text(&output);

    assert!(output.status.success(), "{text}");
    assert!(text.contains("GREETING=Hello from .env\n"), "{text}");
    assert!(text.contains("APP_NAME=app"), "{text}");
    assert!(text.contains("APP_VERSION=1.2.3"), "{text}");
    assert!(
        text.contains("ATHENNA_VERSION=Athenna Framework v"),
        "{text}"
    );
}

#[test]
fn a_command_with_load_app_runs_the_providers_without_their_logs() {
    let output = app(&["greeting"]).output().unwrap();
    let text = text(&output);

    assert!(text.contains("AppProvider boot"), "{text}");
    assert!(text.contains("AppProvider shutdown"), "{text}");
    assert!(!text.contains("successfully booted"), "{text}");
}

#[test]
fn a_command_without_load_app_runs_no_provider() {
    let output = app(&["hello"]).output().unwrap();
    let text = text(&output);

    assert!(output.status.success(), "{text}");
    assert!(text.contains("Hello from a route"), "{text}");
    assert!(!text.contains("AppProvider"), "{text}");
}

#[test]
fn the_environment_of_the_arguments_chooses_the_file() {
    let output = app(&["greeting", "--env=test"]).output().unwrap();
    let text = text(&output);

    assert!(text.contains("GREETING=Hello from .env.test"), "{text}");
}

#[test]
fn the_variables_of_the_process_win_over_env() {
    let output = app(&["greeting"])
        .env("GREETING", "Hello from the process")
        .output()
        .unwrap();
    let text = text(&output);

    assert!(text.contains("GREETING=Hello from the process"), "{text}");
}

#[test]
fn the_folder_of_the_project_may_come_from_app_base_path() {
    let output = app(&["greeting"])
        .current_dir(std::env::temp_dir())
        .env("APP_BASE_PATH", env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    let text = text(&output);

    assert!(text.contains("GREETING=Hello from .env\n"), "{text}");
}

#[test]
fn a_folder_of_app_base_path_that_does_not_exist_stops_the_program() {
    let output = app(&["greeting"])
        .env("APP_BASE_PATH", "/nowhere/at/all")
        .output()
        .unwrap();
    let text = text(&output);

    assert_eq!(output.status.code(), Some(1), "{text}");
    assert!(text.contains("APP_BASE_PATH"), "{text}");
}

#[test]
fn a_command_that_fails_exits_with_1_and_writes_its_error_once() {
    let output = app(&["fail"]).output().unwrap();
    let text = text(&output);

    assert_eq!(output.status.code(), Some(1), "{text}");
    assert_eq!(
        text.matches("The command failed on purpose.").count(),
        1,
        "{text}"
    );
}

#[test]
fn an_unknown_command_fails() {
    let output = app(&["nope"]).output().unwrap();

    assert!(!output.status.success());
}

#[test]
fn the_routes_of_http_are_listed() {
    let output = app(&["route:list"]).output().unwrap();
    let text = text(&output);

    assert!(text.contains("/health"), "{text}");
    assert!(text.contains("/slow"), "{text}");
}
