//! The tests of commands in another process: `TestCommand` and `TestOutput`.
#![allow(clippy::panic)]

use std::future::{Future, IntoFuture};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};

use athenna_common::{Color, CommandOutput};
use athenna_logger::Stream;

use crate::child::{self, CallInChild};
use crate::fake::matches;

/// The binary that `TestCommand::set_artisan_path()` chose.
static ARTISAN_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Run a command of the application in another process, as a user would, and check what it
/// wrote with a [`TestOutput`].
///
/// The process is the binary that Cargo built for the tests of `tests/`: the one named as
/// the package, or the only one. Mocks and fakes of the test do not reach it, but the
/// variables that Athenna read do, as `APP_ENV=test`. To answer its questions, give the
/// lines with `.input()`.
///
/// # Examples
///
/// ```no_run
/// use athenna_artisan::TestCommand;
///
/// # async fn test() {
/// let output = TestCommand::run("greet Ana").await;
///
/// output.assert_succeeded();
/// output.assert_logged("Hello, Ana!");
///
/// let output = TestCommand::run("user:create").input("Ana\nyes\n").await;
/// # }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestCommand;

impl TestCommand {
    /// Run the commands of the next tests with this binary, as when the package has more
    /// than one: `env!("CARGO_BIN_EXE_worker")`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::TestCommand;
    ///
    /// TestCommand::set_artisan_path("target/debug/worker");
    ///
    /// assert_eq!(TestCommand::artisan_path().unwrap().to_str(), Some("target/debug/worker"));
    /// ```
    pub fn set_artisan_path(path: impl AsRef<Path>) {
        *ARTISAN_PATH.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(path.as_ref().to_path_buf());
    }

    /// The binary that runs the commands: the one of `set_artisan_path()`, or the one that
    /// Cargo built. `None` when the package has more than one and none has its name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestCommand;
    ///
    /// if let Some(path) = TestCommand::artisan_path() {
    ///     println!("{}", path.display());
    /// }
    /// ```
    pub fn artisan_path() -> Option<PathBuf> {
        ARTISAN_PATH
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .or_else(child::built)
    }

    /// Run a command, as it would be typed after the name of the program. The text is
    /// split as a shell does, so quotes keep spaces.
    ///
    /// # Panics
    ///
    /// When there is no binary to run, or it cannot start. A command that fails does not
    /// panic: check it with `assert_failed()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_artisan::TestCommand;
    ///
    /// # async fn test() {
    /// let output = TestCommand::run("greet 'Ana Lima'").await;
    ///
    /// output.assert_logged("Hello, Ana Lima!");
    /// # }
    /// ```
    pub fn run(command: impl Into<String>) -> TestRun {
        TestRun {
            call: CallInChild::new(command.into()),
            path: None,
        }
    }
}

/// [`TestCommand::run()`], with its options. `.await` runs it.
///
/// # Examples
///
/// ```no_run
/// use athenna_artisan::TestCommand;
///
/// # async fn test() {
/// let output = TestCommand::run("user:create").input("Ana\nyes\n").await;
/// # }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "it does nothing until `.await`"]
pub struct TestRun {
    /// The call, whose `Debug` leaves the input out.
    call: CallInChild,
    path: Option<PathBuf>,
}

impl TestRun {
    /// Run this command with another binary, only this time.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_artisan::TestCommand;
    ///
    /// # async fn test() {
    /// let output = TestCommand::run("work").path("target/debug/worker").await;
    /// # }
    /// ```
    pub fn path(mut self, path: impl AsRef<Path>) -> Self {
        self.path = Some(path.as_ref().to_path_buf());
        self
    }

    /// What the command reads from its standard input: one line for each question of
    /// `self.prompt`. An empty line takes the default. Without it, each question takes its
    /// default, or the command fails with `E_NO_ANSWER`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_artisan::TestCommand;
    ///
    /// # async fn test() {
    /// let output = TestCommand::run("user:create").input("Ana\nyes\n").await;
    /// # }
    /// ```
    pub fn input(mut self, input: impl Into<Vec<u8>>) -> Self {
        self.call = self.call.input(input);
        self
    }
}

impl IntoFuture for TestRun {
    type Output = TestOutput;
    type IntoFuture = Pin<Box<dyn Future<Output = TestOutput> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let Some(path) = self.path.or_else(TestCommand::artisan_path) else {
                panic!(
                    "there is no binary to run the command: give it with \
                     `TestCommand::set_artisan_path(env!(\"CARGO_BIN_EXE_<name>\"))`"
                );
            };

            match self.call.path(&path).await {
                Ok(output) => TestOutput::new(output),
                Err(error) => panic!(
                    "the command could not run with `{}`: {error}",
                    path.display()
                ),
            }
        })
    }
}

/// What a command of [`TestCommand::run()`] wrote and how it ended, with asserts.
///
/// The asserts look at `stdout` and `stderr`, without colors; `.stdout()` and `.stderr()`
/// look at one of them only. `output` has the text as it was written.
///
/// # Examples
///
/// ```
/// use athenna_artisan::TestOutput;
/// use athenna_common::CommandOutput;
///
/// let output = TestOutput::new(CommandOutput {
///     stdout: "Hello, Ana!".to_string(),
///     stderr: "It is late".to_string(),
///     exit_code: Some(0),
/// });
///
/// output.assert_succeeded();
/// output.assert_logged("Hello, Ana!");
/// output.stderr().assert_logged("It is late");
/// output.stdout().assert_not_logged("It is late");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct TestOutput {
    /// What the command wrote and its exit code, as they were.
    pub output: CommandOutput,
    stream: Option<Stream>,
}

impl TestOutput {
    /// The asserts of an output.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestOutput;
    /// use athenna_common::CommandOutput;
    ///
    /// let output = TestOutput::new(CommandOutput { exit_code: Some(1), ..CommandOutput::default() });
    ///
    /// output.assert_failed();
    /// ```
    pub fn new(output: CommandOutput) -> Self {
        Self {
            output,
            stream: None,
        }
    }

    /// Look at `stdout` only.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestOutput;
    /// use athenna_common::CommandOutput;
    ///
    /// let output = TestOutput::new(CommandOutput { stdout: "Ready".to_string(), ..CommandOutput::default() });
    ///
    /// output.stdout().assert_logged("Ready");
    /// ```
    pub fn stdout(&self) -> Self {
        Self {
            output: self.output.clone(),
            stream: Some(Stream::Stdout),
        }
    }

    /// Look at `stderr` only.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestOutput;
    /// use athenna_common::CommandOutput;
    ///
    /// let output = TestOutput::new(CommandOutput { stderr: "It failed".to_string(), ..CommandOutput::default() });
    ///
    /// output.stderr().assert_logged("It failed");
    /// ```
    pub fn stderr(&self) -> Self {
        Self {
            output: self.output.clone(),
            stream: Some(Stream::Stderr),
        }
    }

    /// Fail the test when the command did not exit with `code`.
    ///
    /// # Panics
    ///
    /// When the exit code is another one, or a signal stopped the command.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestOutput;
    /// use athenna_common::CommandOutput;
    ///
    /// let output = TestOutput::new(CommandOutput { exit_code: Some(130), ..CommandOutput::default() });
    ///
    /// output.assert_exit_code(130);
    /// ```
    #[track_caller]
    pub fn assert_exit_code(&self, code: i32) {
        assert!(
            self.output.exit_code == Some(code),
            "expected the exit code {code}, but it was {}{}",
            self.ended(),
            self.errors()
        );
    }

    /// Fail the test when the command exited with `code`.
    ///
    /// # Panics
    ///
    /// When the exit code is that one.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestOutput;
    /// use athenna_common::CommandOutput;
    ///
    /// let output = TestOutput::new(CommandOutput { exit_code: Some(0), ..CommandOutput::default() });
    ///
    /// output.assert_is_not_exit_code(1);
    /// ```
    #[track_caller]
    pub fn assert_is_not_exit_code(&self, code: i32) {
        assert!(
            self.output.exit_code != Some(code),
            "expected an exit code other than {code}"
        );
    }

    /// Fail the test when the command did not exit with 0.
    ///
    /// # Panics
    ///
    /// When the exit code is another one, or a signal stopped the command.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestOutput;
    /// use athenna_common::CommandOutput;
    ///
    /// let output = TestOutput::new(CommandOutput { exit_code: Some(0), ..CommandOutput::default() });
    ///
    /// output.assert_succeeded();
    /// ```
    #[track_caller]
    pub fn assert_succeeded(&self) {
        self.assert_exit_code(0);
    }

    /// Fail the test when the command exited with 0.
    ///
    /// # Panics
    ///
    /// When the exit code is 0.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestOutput;
    /// use athenna_common::CommandOutput;
    ///
    /// let output = TestOutput::new(CommandOutput { exit_code: Some(1), ..CommandOutput::default() });
    ///
    /// output.assert_failed();
    /// ```
    #[track_caller]
    pub fn assert_failed(&self) {
        self.assert_is_not_exit_code(0);
    }

    /// Fail the test when nothing written has this text.
    ///
    /// # Panics
    ///
    /// When the text is not there.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestOutput;
    /// use athenna_common::CommandOutput;
    ///
    /// let output = TestOutput::new(CommandOutput { stdout: "Saved 7 users".to_string(), ..CommandOutput::default() });
    ///
    /// output.assert_logged("Saved 7 users");
    /// ```
    #[track_caller]
    pub fn assert_logged(&self, text: &str) {
        assert!(
            self.texts().iter().any(|written| written.contains(text)),
            "expected {} to have {text:?}, but {}",
            self.place(),
            self.written()
        );
    }

    /// Fail the test when something written has this text.
    ///
    /// # Panics
    ///
    /// When the text is there.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestOutput;
    /// use athenna_common::CommandOutput;
    ///
    /// let output = TestOutput::new(CommandOutput::default());
    ///
    /// output.assert_not_logged("password");
    /// ```
    #[track_caller]
    pub fn assert_not_logged(&self, text: &str) {
        assert!(
            !self.texts().iter().any(|written| written.contains(text)),
            "expected {} not to have {text:?}, but {}",
            self.place(),
            self.written()
        );
    }

    /// Fail the test when nothing written matches the regular expression.
    ///
    /// # Panics
    ///
    /// When nothing matches, or when the expression is not valid.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestOutput;
    /// use athenna_common::CommandOutput;
    ///
    /// let output = TestOutput::new(CommandOutput { stdout: "Seeded in 12ms".to_string(), ..CommandOutput::default() });
    ///
    /// output.assert_log_matches(r"Seeded in \d+ms");
    /// ```
    #[track_caller]
    pub fn assert_log_matches(&self, pattern: &str) {
        assert!(
            self.texts().iter().any(|written| matches(pattern, written)),
            "expected {} to match {pattern:?}, but {}",
            self.place(),
            self.written()
        );
    }

    /// Fail the test when something written matches the regular expression.
    ///
    /// # Panics
    ///
    /// When something matches, or when the expression is not valid.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TestOutput;
    /// use athenna_common::CommandOutput;
    ///
    /// let output = TestOutput::new(CommandOutput::default());
    ///
    /// output.assert_log_not_matches(r"\[  error  \]");
    /// ```
    #[track_caller]
    pub fn assert_log_not_matches(&self, pattern: &str) {
        assert!(
            !self.texts().iter().any(|written| matches(pattern, written)),
            "expected {} not to match {pattern:?}, but {}",
            self.place(),
            self.written()
        );
    }

    /// The texts that the asserts look at, without colors.
    fn texts(&self) -> Vec<String> {
        let stdout = || Color::remove_colors(&self.output.stdout);
        let stderr = || Color::remove_colors(&self.output.stderr);

        match self.stream {
            Some(Stream::Stdout) => vec![stdout()],
            Some(Stream::Stderr) => vec![stderr()],
            None => vec![stdout(), stderr()],
        }
    }

    /// What the asserts look at, as a failure names it.
    fn place(&self) -> &'static str {
        match self.stream {
            Some(Stream::Stdout) => "stdout",
            Some(Stream::Stderr) => "stderr",
            None => "stdout or stderr",
        }
    }

    /// What the command wrote, for a failure.
    fn written(&self) -> String {
        let texts = self.texts();
        let names = match self.stream {
            Some(Stream::Stdout) => vec!["stdout"],
            Some(Stream::Stderr) => vec!["stderr"],
            None => vec!["stdout", "stderr"],
        };

        names
            .into_iter()
            .zip(texts)
            .map(|(name, text)| format!("{name} is:\n{text}"))
            .collect::<Vec<_>>()
            .join("\nand ")
    }

    /// How the command ended, for a failure.
    fn ended(&self) -> String {
        match self.output.exit_code {
            Some(code) => code.to_string(),
            None => "none, as a signal stopped the command".to_string(),
        }
    }

    /// What the command wrote to `stderr`, for a failure of the exit code.
    fn errors(&self) -> String {
        match self.output.stderr.trim() {
            "" => String::new(),
            errors => format!(". stderr is:\n{}", Color::remove_colors(errors)),
        }
    }
}
