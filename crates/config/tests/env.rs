//! `EnvTest` and `EnvHelperTest` of the Node.js version.
//!
//! nextest runs each test in its own process, so a test may change the folder of the
//! process and the variables of Athenna. The variables of the process itself are only
//! changed in a child process, because that is `unsafe`.

use std::path::Path;

use athenna_config::prelude::*;
use serde_json::{Value, json};

use support::{in_child, is_child, project};

/// What the tests of this file share.
#[cfg(test)]
mod support {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// A folder with copies of the files of `fixtures/env`, as the folder of the process.
    pub fn project(files: &[&str]) -> PathBuf {
        let folder = std::env::temp_dir().join(format!(
            "athenna-config-{}-{}",
            std::process::id(),
            std::thread::current()
                .name()
                .unwrap_or("test")
                .replace("::", "-")
        ));
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/env");

        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();

        for file in files {
            std::fs::copy(fixtures.join(file), folder.join(file)).unwrap();
        }

        std::env::set_current_dir(&folder).unwrap();

        // On macOS, the temporary folder is a link to another one.
        std::env::current_dir().unwrap()
    }

    /// Run one test of this file again, in a child process with these variables.
    pub fn in_child(test: &str, variables: &[(&str, &str)]) {
        let status = Command::new(std::env::current_exe().unwrap())
            .args([test, "--exact", "--nocapture", "--test-threads=1"])
            .env("ATHENNA_CONFIG_CHILD", "1")
            .envs(variables.iter().copied())
            .status()
            .unwrap();

        assert!(status.success(), "the child process failed: {test}");
    }

    /// A test that only runs inside [`in_child()`].
    pub fn is_child() -> bool {
        std::env::var_os("ATHENNA_CONFIG_CHILD").is_some()
    }
}

#[test]
fn converts_to_the_type_of_the_default() {
    project(&[".env", ".env.other", ".env.testing"]);
    Env::set("APP_ENV", "");
    Env::load_file(".env").unwrap();

    assert_eq!(env::<u16, _>("NUMBER_ENV", 0), 10);
    assert_eq!(env::<String, _>("NUMBER_ENV", ""), "10");
    assert!(env::<bool, _>("BOOLEAN_ENV", false));
    assert_eq!(env::<String, _>("BOOLEAN_ENV", ""), "true");
    assert_eq!(
        env::<Value, _>("OBJECT_ENV", Value::Null),
        json!({ "name": "Ana" })
    );
    assert_eq!(env::<String, _>("OBJECT_ENV", ""), r#"{"name":"Ana"}"#);
}

#[test]
fn falls_back_to_the_default_when_the_variable_does_not_exist() {
    assert!(!env::<bool, _>("NO_EXIST", false));
    assert_eq!(env::<Option<String>, _>("NO_EXIST", None), None);
    assert_eq!(env::<String, _>("NO_EXIST", "${NUMBER_ENV}"), "");
}

#[test]
fn replaces_variables_inside_other_variables() {
    project(&[".env"]);
    Env::load_file(".env").unwrap();

    assert_eq!(env::<String, _>("ENV_IN_ENV", ""), "10-true");
    assert_eq!(
        env::<Value, _>("ENV_IN_ENV_JSON", Value::Null),
        json!({ "maintainers": { "name": "Ana" } })
    );
    assert_eq!(
        env::<String, _>("ENV_IN_ENV_JSON", ""),
        r#"{ "maintainers": {"name":"Ana"} }"#
    );
    assert_eq!(env::<String, _>("NO_EXIST", "${NUMBER_ENV}-a"), "10-a");
}

#[test]
fn a_text_default_keeps_the_text() {
    project(&[".env"]);
    Env::load_file(".env").unwrap();
    Env::set("STRING_NUMBER_ENV", "(10)");

    assert_eq!(env::<String, _>("NUMBER_ENV", "10"), "10");
    assert_eq!(env::<String, _>("STRING_NUMBER_ENV", "(10)"), "(10)");
}

#[test]
fn a_value_that_does_not_convert_gives_the_default() {
    Env::set("WRONG_NUMBER", "abc");
    Env::set("LEADING_ZERO", "01234");

    assert_eq!(env::<u16, _>("WRONG_NUMBER", 3000), 3000);
    assert_eq!(env::<String, _>("LEADING_ZERO", ""), "01234");
    assert_eq!(env::<u32, _>("LEADING_ZERO", 0), 1234);
}

#[test]
fn an_empty_variable_gives_the_default() {
    Env::set("EMPTY", "");
    Env::set("EMPTY_INSIDE", "${NOTHING}");

    assert_eq!(env::<String, _>("EMPTY", "default"), "default");
    assert_eq!(env::<String, _>("EMPTY_INSIDE", "default"), "default");
}

#[test]
fn a_variable_that_names_itself_stops() {
    Env::set("ITSELF", "a${ITSELF}");

    assert!(env::<String, _>("ITSELF", "").starts_with("aaaa"));
}

#[test]
fn works_without_an_env_file() {
    project(&[]);
    Env::set("APP_ENV", "undefined");

    assert_eq!(Env::load().unwrap(), None);
    assert_eq!(env::<String, _>("APP_ENV", ""), "undefined");
    assert_eq!(env::<Option<String>, _>("OTHER_DEFINED", None), None);
}

#[test]
fn resolves_the_default_env_file() {
    let folder = project(&[".env", ".env.testing"]);

    Env::set("APP_ENV", "");

    assert_eq!(Env::load().unwrap(), Some(folder.join(".env")));
    assert_eq!(env::<String, _>("ENV", ""), "production");
}

#[test]
fn resolves_the_env_file_of_app_env() {
    let folder = project(&[".env", ".env.testing"]);

    Env::set("APP_ENV", "testing");

    assert_eq!(Env::load().unwrap(), Some(folder.join(".env.testing")));
    assert_eq!(env::<String, _>("ENV_TESTING", ""), "testing");
}

#[test]
fn resolves_more_than_one_env_file() {
    project(&[".env", ".env.testing"]);
    Env::set("APP_ENV", "");
    Env::load().unwrap();
    Env::set("APP_ENV", "testing");
    Env::load().unwrap();

    assert_eq!(env::<String, _>("ENV", ""), "production");
    assert_eq!(env::<String, _>("ENV_TESTING", ""), "testing");
}

#[test]
fn the_first_file_keeps_its_values() {
    project(&[".env", ".env.testing"]);
    Env::set("PRESET", "true");
    Env::load_file(".env").unwrap();
    Env::load_file(".env.testing").unwrap();

    assert!(env::<bool, _>("PRESET", false));
}

#[test]
fn override_env_lets_the_file_replace_the_values() {
    project(&[".env", ".env.testing"]);
    Env::set("OVERRIDE_ENV", "true");
    Env::set("PRESET", "true");
    Env::load_file(".env").unwrap();
    Env::load_file(".env.testing").unwrap();

    assert!(!env::<bool, _>("PRESET", true));
}

#[test]
fn reads_app_env_from_the_env_file_when_nothing_else_sets_it() {
    let folder = project(&[".env", ".env.other"]);

    assert_eq!(Env::load().unwrap(), Some(folder.join(".env.other")));
    assert!(env::<bool, _>("OTHER_DEFINED", false));
    assert_eq!(env::<String, _>("APP_ENV", ""), "other");
}

#[test]
fn reads_any_env_file() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/env");

    assert!(Env::load_file(fixtures.join(".env.path")).unwrap());
    assert_eq!(env::<String, _>("ENV", ""), "env.path");
}

#[test]
fn a_missing_env_file_is_not_an_error() {
    assert!(!Env::load_file("fixtures/.env.not-found").unwrap());
}

#[test]
fn a_folder_without_env_file_loads_nothing() {
    project(&[".env.other"]);

    assert_eq!(Env::load().unwrap(), None);
    assert_eq!(env::<Option<String>, _>("APP_ENV", None), None);
    assert_eq!(env::<Option<String>, _>("OTHER_DEFINED", None), None);
}

#[test]
fn an_env_file_without_app_env_is_the_one_loaded() {
    let folder = project(&[".env", ".env.other"]);
    let text = std::fs::read_to_string(folder.join(".env")).unwrap();

    std::fs::write(folder.join(".env"), text.replace("APP_ENV=\"other\"", "")).unwrap();

    assert_eq!(Env::load().unwrap(), Some(folder.join(".env")));
    assert_eq!(env::<Option<String>, _>("APP_ENV", None), None);
    assert_eq!(env::<u16, _>("NUMBER_ENV", 0), 10);
    assert_eq!(env::<Option<String>, _>("OTHER_DEFINED", None), None);
}

#[test]
fn app_env_of_the_file_only_counts_when_its_file_exists() {
    let folder = project(&[".env", ".env.other"]);
    let text = std::fs::read_to_string(folder.join(".env")).unwrap();

    std::fs::write(
        folder.join(".env"),
        text.replace("APP_ENV=\"other\"", "APP_ENV=\"missing\""),
    )
    .unwrap();

    assert_eq!(Env::load().unwrap(), Some(folder.join(".env")));
    assert_eq!(env::<u16, _>("NUMBER_ENV", 0), 10);
    assert_eq!(env::<Option<String>, _>("OTHER_DEFINED", None), None);
    assert_eq!(env::<String, _>("APP_ENV", ""), "missing");
}

#[test]
fn only_the_name_app_env_counts_in_the_file() {
    let folder = project(&[".env", ".env.other"]);

    std::fs::write(folder.join(".env"), "MY_APP_ENV=other\nNUMBER_ENV=10\n").unwrap();

    assert_eq!(Env::load().unwrap(), Some(folder.join(".env")));
    assert_eq!(env::<Option<String>, _>("OTHER_DEFINED", None), None);
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_without_its_content() {
    let folder = project(&[]);

    std::fs::create_dir(folder.join(".env.folder")).unwrap();

    let error = Env::load_file(folder.join(".env.folder")).unwrap_err();

    assert!(matches!(error, ConfigError::File { .. }), "{error:?}");
}

#[test]
fn reading_a_file_clears_the_configuration() {
    project(&[".env"]);
    Config::set("app.name", "Changed").unwrap();
    Env::load_file(".env").unwrap();

    assert_eq!(Config::get::<App>().name, "Athenna");
}

#[test]
fn the_variables_of_the_process_come_before_the_file() {
    in_child(
        "child_keeps_the_variables_of_the_process",
        &[("PRESET", "true")],
    );
}

#[test]
fn child_keeps_the_variables_of_the_process() {
    if !is_child() {
        return;
    }

    project(&[".env"]);
    Env::load_file(".env").unwrap();

    assert!(env::<bool, _>("PRESET", false));
    assert!(
        !Env::variables().iter().any(|(name, _)| name == "PRESET"),
        "the boot must not give it to the process again"
    );
}

#[test]
fn override_env_of_the_process_lets_the_file_replace_the_values() {
    in_child(
        "child_lets_the_file_replace_the_variables",
        &[("PRESET", "true"), ("OVERRIDE_ENV", "(true)")],
    );
}

#[test]
fn child_lets_the_file_replace_the_variables() {
    if !is_child() {
        return;
    }

    project(&[".env"]);
    Env::load_file(".env").unwrap();

    assert!(!env::<bool, _>("PRESET", true));
}

#[test]
fn app_env_of_the_process_chooses_the_file() {
    in_child(
        "child_reads_app_env_of_the_process",
        &[("APP_ENV", "testing")],
    );
}

#[test]
fn child_reads_app_env_of_the_process() {
    if !is_child() {
        return;
    }

    let folder = project(&[".env", ".env.testing"]);

    assert_eq!(Env::load().unwrap(), Some(folder.join(".env.testing")));
    assert_eq!(env::<String, _>("ENV_TESTING", ""), "testing");
}
