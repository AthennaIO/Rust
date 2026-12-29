//! The driver `console`, seen from outside: each test runs again in a process of its own,
//! which writes, and the test reads what it wrote.

use std::io::{BufRead, BufReader};
use std::process::{Command, Output, Stdio};

use athenna_logger::prelude::*;

/// Run the test again in a child process, with `ATHENNA_CHILD`, and return what it wrote.
#[allow(clippy::unwrap_used)]
fn child(test: &str) -> Output {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env("ATHENNA_CHILD", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn is_child() -> bool {
    std::env::var_os("ATHENNA_CHILD").is_some()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn info_goes_to_stdout_and_error_to_stderr() {
    if is_child() {
        let log = Log::vanilla(Channel::console().formatter("cli")).unwrap();

        log.info("to stdout");
        log.error("to stderr");

        return;
    }

    let output = child("info_goes_to_stdout_and_error_to_stderr");
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);

    assert!(stdout.contains("[  info  ] to stdout\n"), "{stdout}");
    assert!(!stdout.contains("to stderr"), "{stdout}");
    assert!(stderr.contains("[  error  ] to stderr\n"), "{stderr}");
}

#[test]
fn a_stream_sends_every_level_to_it() {
    if is_child() {
        let log = Log::vanilla(Channel::console().formatter("cli").stream(Stream::Stderr)).unwrap();

        log.info("to stderr too");

        return;
    }

    let output = child("a_stream_sends_every_level_to_it");

    assert!(text(&output.stderr).contains("[  info  ] to stderr too"));
    assert!(!text(&output.stdout).contains("to stderr too"));
}

#[test]
fn the_default_without_configuration_writes_the_simple_line_of_node() {
    if is_child() {
        Log::info("Order shipped");

        return;
    }

    let output = child("the_default_without_configuration_writes_the_simple_line_of_node");
    let stdout = text(&output.stdout);
    let line = stdout
        .lines()
        .find(|line| line.contains("Order shipped"))
        .unwrap_or_default();

    assert!(line.starts_with("[INFO] - "), "{stdout}");
    assert!(
        line.ends_with(&format!("({}) Order shipped", output_pid(line))),
        "{line}"
    );
}

fn output_pid(line: &str) -> String {
    line.split('(')
        .nth(1)
        .and_then(|rest| rest.split(')').next())
        .unwrap_or_default()
        .to_string()
}

#[test]
fn a_closed_terminal_does_not_stop_the_application() {
    if is_child() {
        for line in 0..2_000 {
            Log::info(format!("line {line}"));
        }

        Log::error("the end");
        eprintln!("the child finished");

        return;
    }

    let mut process = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_closed_terminal_does_not_stop_the_application",
            "--nocapture",
        ])
        .env("ATHENNA_CHILD", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    // The test runner writes its first line, and then the reading side closes, so each
    // log fails to be written.
    let mut stdout = BufReader::new(process.stdout.take().unwrap());
    let mut first = String::new();

    stdout.read_line(&mut first).unwrap();
    drop(stdout);

    let output = process.wait_with_output().unwrap();

    assert!(
        text(&output.stderr).contains("the child finished"),
        "{}",
        text(&output.stderr)
    );
}
