//! `athenna check`: what has to pass before somebody, or an agent, says that it is ready.

use std::process::Stdio;
use std::time::Instant;

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;
use tokio::process::Command as Process;

use crate::lint::Project;

/// How much of a step that failed is shown: its end, where the errors are.
const LINES: usize = 80;

/// Run the format, the lint, clippy and the tests. It only shows what failed.
#[command("check")]
pub struct CheckCommand {
    /// Do not run the tests.
    #[opt]
    no_tests: bool,
}

impl Command for CheckCommand {
    async fn handle(&mut self) -> Result<()> {
        if !self.no_tests && !has_nextest().await {
            let message = "The tests need nextest: run `cargo install cargo-nextest --locked`.";

            return Err(Exception::new(message).code("E_SIMPLE_CLI"));
        }

        let mut failed = Vec::new();

        for step in self.steps().await? {
            let started = Instant::now();
            let output = step.process().output().await?;
            let time = started.elapsed().as_secs_f32();

            if output.status.success() {
                self.logger.success(format!("{} ({time:.1}s)", step.name));

                continue;
            }

            let text = [output.stdout, output.stderr].concat();

            println!("{}", end_of(&String::from_utf8_lossy(&text)));
            self.logger.error(format!("{} ({time:.1}s)", step.name));
            failed.push(step.name);

            // The tests of code that does not compile only repeat the same errors.
            if step.name == "clippy" {
                break;
            }
        }

        if failed.is_empty() {
            return Ok(());
        }

        let message = format!("Not ready yet: {} failed.", failed.join(", "));

        Err(Exception::new(message).code("E_SIMPLE_CLI"))
    }
}

/// A program of the check and its arguments.
struct Step {
    name: &'static str,
    program: String,
    arguments: Vec<String>,
}

impl CheckCommand {
    async fn steps(&self) -> Result<Vec<Step>> {
        let project = Project::find(&std::env::current_dir()?)?;
        let itself = std::env::current_exe()?;
        let mut steps = vec![
            format_step(&project),
            Step::new("lint", &itself.to_string_lossy(), "lint"),
            Step::new(
                "clippy",
                "cargo",
                "clippy --workspace --all-targets --quiet -- -D warnings",
            ),
        ];

        if !self.no_tests {
            // nextest gives a process to each test, so a fake never leaks to another one. It
            // does not run the examples of the docs.
            steps.push(Step::new(
                "tests",
                "cargo",
                "nextest run --workspace --no-tests=pass",
            ));

            if project.has_library {
                steps.push(Step::new(
                    "examples",
                    "cargo",
                    "test --workspace --doc --quiet",
                ));
            }
        }

        Ok(steps)
    }
}

/// `cargo fmt --all` also reads the packages outside the project that it depends on.
fn format_step(project: &Project) -> Step {
    let packages = project
        .packages
        .iter()
        .map(|package| format!(" --package {}", package.name));
    // `-l` shows the files, and not each line: `cargo fmt` fixes them all.
    let arguments = format!("fmt --check{} -- -l", packages.collect::<String>());

    Step::new("format", "cargo", &arguments)
}

impl Step {
    fn new(name: &'static str, program: &str, arguments: &str) -> Self {
        let arguments = arguments.split(' ').map(str::to_string).collect();

        Self {
            name,
            program: program.to_string(),
            arguments,
        }
    }

    fn process(&self) -> Process {
        let mut process = Process::new(&self.program);

        process
            .args(&self.arguments)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        process
    }
}

async fn has_nextest() -> bool {
    let output = Process::new("cargo")
        .args(["nextest", "--version"])
        .output()
        .await;

    output.is_ok_and(|output| output.status.success())
}

fn end_of(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let hidden = lines.len().saturating_sub(LINES);
    let end = lines[hidden..].join("\n");

    if hidden == 0 {
        end
    } else {
        format!("({hidden} lines before these)\n{end}")
    }
}

#[cfg(test)]
mod tests {
    use super::{LINES, end_of};

    #[test]
    fn shows_the_end_of_a_long_output() {
        let text = (1..=LINES + 5)
            .map(|line| format!("{line}\n"))
            .collect::<String>();

        assert!(end_of(&text).starts_with("(5 lines before these)\n6\n7\n"));
        assert_eq!(end_of("1\n2\n"), "1\n2");
    }
}
