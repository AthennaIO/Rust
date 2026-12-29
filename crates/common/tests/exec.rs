//! Tests of `Exec`. They run small programs of Unix systems.
#![cfg(unix)]

use std::time::Instant;

use athenna_common::CommonError;
use athenna_common::prelude::*;

#[tokio::test]
async fn a_command_runs_without_a_shell() {
    let output = Exec::command("echo hello $HOME && ls").await.unwrap();

    assert_eq!(output.stdout, "hello $HOME && ls");
    assert_eq!(output.exit_code, Some(0));
}

#[tokio::test]
async fn a_backslash_keeps_a_space_in_the_argument() {
    let output = Exec::command("printf %s|%s a\\ b c").await.unwrap();

    assert_eq!(output.stdout, "a b|c");

    let output = Exec::command("printf")
        .arg("%s")
        .arg("with spaces")
        .await
        .unwrap();

    assert_eq!(output.stdout, "with spaces");
}

#[tokio::test]
async fn the_shell_reads_operators() {
    let output = Exec::shell("echo a && echo b | tr b c").await.unwrap();

    assert_eq!(output.stdout, "a\nc");
}

#[tokio::test]
async fn a_failure_is_an_error_without_the_arguments() {
    let error = Exec::command("ls --password=secret /does-not-exist")
        .await
        .unwrap_err();

    let CommonError::CommandFailed {
        program,
        exit_code,
        stderr,
    } = &error
    else {
        panic!("{error:?}");
    };

    assert_eq!(program, "ls");
    assert!(exit_code.is_some_and(|code| code != 0));
    assert!(!stderr.is_empty());

    let exception = Exception::from(error);

    assert_eq!(exception.code, "E_COMMON_COMMAND_FAILED");
    assert!(
        exception
            .message
            .starts_with("`ls` failed with the exit code "),
        "{}",
        exception.message
    );
    assert!(!exception.message.contains("secret"));
    assert!(!exception.to_log().to_string().contains("--password"));
}

#[tokio::test]
async fn a_failure_can_be_an_output() {
    let output = Exec::shell("echo oops >&2; exit 3")
        .reject(false)
        .await
        .unwrap();

    assert_eq!(output.exit_code, Some(3));
    assert_eq!(output.stderr, "oops");
}

#[tokio::test]
async fn a_program_that_does_not_exist() {
    let error = Exec::command("athenna-does-not-exist --flag")
        .await
        .unwrap_err();

    assert!(
        matches!(&error, CommonError::Io { kind: std::io::ErrorKind::NotFound, path, .. } if path == "athenna-does-not-exist"),
        "{error:?}"
    );
}

#[tokio::test]
async fn options_reach_the_program() {
    let tmp = std::env::temp_dir();
    let output = Exec::shell("pwd; echo $ATHENNA_TEST")
        .cwd(&tmp)
        .env("ATHENNA_TEST", "yes")
        .await
        .unwrap();
    let lines: Vec<&str> = output.stdout.lines().collect();

    assert_eq!(
        std::fs::canonicalize(lines[0]).unwrap(),
        std::fs::canonicalize(&tmp).unwrap()
    );
    assert_eq!(lines[1], "yes");
}

#[tokio::test]
async fn the_input_is_sent() {
    let output = Exec::command("wc -l").input("a\nb\nc\n").await.unwrap();

    assert_eq!(output.stdout.trim(), "3");

    // A big input does not block while the program writes its output.
    let big = "x".repeat(1024 * 1024);
    let output = Exec::command("cat").input(big.clone()).await.unwrap();

    assert_eq!(output.stdout.len(), big.len());
}

#[tokio::test]
async fn a_slow_program_is_stopped() {
    let start = Instant::now();
    let error = Exec::command("sleep 5")
        .timeout(100.milliseconds())
        .await
        .unwrap_err();

    assert_eq!(error, CommonError::Timeout(100.milliseconds()));
    assert!(start.elapsed() < 2.seconds());
}

#[tokio::test]
async fn a_dropped_command_stops_its_program() {
    let marker = std::env::temp_dir().join(format!("athenna-{}", Str::random(12)));
    let script = format!("sleep 1; touch {}", marker.display());

    let result = Timeout::when(Exec::shell(&script))
        .after(200.milliseconds())
        .race()
        .await;

    assert!(result.is_err());
    sleep(1500.milliseconds()).await;
    assert!(
        !marker.exists(),
        "the program kept running after it was dropped"
    );
}

#[tokio::test]
async fn install_adds_the_crates_with_cargo() {
    let tmp = std::env::temp_dir().join(format!("athenna-{}", Str::random(12)));

    std::fs::create_dir_all(&tmp).unwrap();
    Exec::command("cargo new --vcs none --lib helper")
        .cwd(&tmp)
        .await
        .unwrap();
    Exec::command("cargo new --vcs none app")
        .cwd(&tmp)
        .await
        .unwrap();

    // A crate from a folder needs no internet.
    Exec::install(["--path", "../helper"])
        .arg("--dev")
        .arg("--offline")
        .cwd(tmp.join("app"))
        .await
        .unwrap();

    let manifest = std::fs::read_to_string(tmp.join("app/Cargo.toml")).unwrap();

    assert!(
        manifest.contains("[dev-dependencies]\nhelper = { path = \"../helper\""),
        "{manifest}"
    );

    let output = Exec::install(["athenna-does-not-exist"])
        .arg("--offline")
        .cwd(tmp.join("app"))
        .reject(false)
        .await
        .unwrap();

    assert_ne!(output.exit_code, Some(0));
    assert!(!output.stderr.is_empty());

    let error = Exec::install(["athenna-does-not-exist"])
        .arg("--offline")
        .cwd(tmp.join("app"))
        .await
        .unwrap_err();

    assert!(
        matches!(error, CommonError::CommandFailed { ref program, .. } if program == "cargo"),
        "{error:?}"
    );
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[tokio::test]
async fn artisan_runs_this_same_program() {
    // In a test, this program is the one of the tests, which knows `--list`.
    let output = Exec::artisan(["--list"]).await.unwrap();

    assert_eq!(output.exit_code, Some(0));
    assert_eq!(output.stdout, "");

    let error = Exec::artisan(["--athenna-unknown-flag"]).await.unwrap_err();
    let program = std::env::current_exe()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();

    assert!(
        matches!(error, CommonError::CommandFailed { program: ref name, .. } if *name == program),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_command_with_another_folder_runs_once() {
    let root = std::env::temp_dir().join(format!("athenna-exec-once-{}", std::process::id()));
    let work = root.join("work");
    let other = root.join("other");
    let marker = root.join("marker");
    let script = format!("#!/bin/sh\necho \"$0\" >> {}\n", marker.display());

    for folder in [work.join("bin"), other.clone()] {
        std::fs::create_dir_all(&folder).unwrap();

        let file = folder.join("probe");

        std::fs::write(&file, &script).unwrap();
        std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
    }

    Exec::command("probe")
        .cwd(&work)
        .env("PATH", format!("bin:{}:/usr/bin:/bin", other.display()))
        .await
        .unwrap();

    let runs = std::fs::read_to_string(&marker).unwrap();

    std::fs::remove_dir_all(&root).unwrap();

    assert_eq!(
        runs.lines().collect::<Vec<_>>(),
        [work.join("bin/probe").display().to_string()]
    );
}

/// Rust on macOS starts the program twice when the `PATH` of the parent has a relative folder
/// that the new working folder also has. The test runs itself again with that `PATH`.
#[tokio::test]
async fn a_relative_folder_of_the_path_does_not_run_the_program_twice() {
    let Ok(work) = std::env::var("ATHENNA_EXEC_ONCE_WORK") else {
        let root = std::env::temp_dir().join(format!("athenna-exec-twice-{}", std::process::id()));
        let work = root.join("work");
        let other = root.join("other");
        let marker = root.join("marker");
        let script = format!("#!/bin/sh\necho \"$0\" >> {}\n", marker.display());

        for folder in [work.join("bin"), other.clone()] {
            std::fs::create_dir_all(&folder).unwrap();

            let file = folder.join("probe");

            std::fs::write(&file, &script).unwrap();
            std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .unwrap();
        }

        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "a_relative_folder_of_the_path_does_not_run_the_program_twice",
                "--exact",
            ])
            // A relative working folder, from the folder of the child.
            .current_dir(&root)
            .env("ATHENNA_EXEC_ONCE_WORK", "work")
            .env("PATH", format!("bin:{}:/usr/bin:/bin", other.display()))
            .status()
            .unwrap();
        let runs = std::fs::read_to_string(&marker).unwrap_or_default();
        // macOS writes `/var` of the temporary folder as `/private/var`.
        let expected = std::fs::canonicalize(work.join("bin/probe")).unwrap();

        std::fs::remove_dir_all(&root).unwrap();

        assert!(status.success());
        assert_eq!(
            runs.lines().collect::<Vec<_>>(),
            [expected.display().to_string()]
        );
        return;
    };

    Exec::command("probe").cwd(work).await.unwrap();
}

#[tokio::test]
async fn a_program_that_no_folder_of_the_path_has_is_not_found() {
    let result = Exec::command("athenna-program-that-does-not-exist")
        .cwd(std::env::temp_dir())
        .await;

    assert!(result.is_err());
}
