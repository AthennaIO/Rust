use std::future::{Future, IntoFuture};
use std::path::{Path as StdPath, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncWriteExt;

use crate::CommonError;

/// Run programs of the computer, such as `git` or `cargo`.
///
/// A command is only a description until it is awaited, so the options can be chained
/// before: `Exec::command("git status").cwd("app").await?`.
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
///
/// # async fn run() -> Result<()> {
/// let output = Exec::command("git status --short").cwd("app").await?;
///
/// println!("{}", output.stdout);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exec;

/// A program to run, made by [`Exec`]. Await it to run it.
///
/// When it is dropped before it ends, as by a [`Timeout`](crate::Timeout), the program
/// is stopped. The programs that it started in turn, as the ones of a shell, may keep
/// running.
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
///
/// # async fn run() -> Result<()> {
/// let output = Exec::command("cargo build").env("CARGO_TERM_COLOR", "never").reject(false).await?;
///
/// if output.exit_code != Some(0) {
///     println!("{}", output.stderr);
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "a command only runs when it is awaited"]
pub struct Command {
    program: String,
    args: Vec<String>,
    cwd: Option<PathBuf>,
    envs: Vec<(String, String)>,
    input: Option<Vec<u8>>,
    reject: bool,
    timeout: Option<Duration>,
    inherit: bool,
}

/// What a program wrote and how it ended.
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
///
/// # async fn run() -> Result<()> {
/// let CommandOutput { stdout, exit_code, .. } = Exec::command("ls").await?;
///
/// assert_eq!(exit_code, Some(0));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandOutput {
    /// The normal output, without the last line break.
    pub stdout: String,
    /// The error output, without the last line break.
    pub stderr: String,
    /// The exit code, or `None` when a signal stopped the program.
    pub exit_code: Option<i32>,
}

impl Exec {
    /// Run a program with its arguments, split by the spaces. It never goes through a
    /// shell, so `&&`, `|` and `$HOME` are only text. Write `\ ` for a space inside an
    /// argument.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let output = Exec::command("git clone --branch main https://github.com/AthennaIO/Athenna.git").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn command(command: &str) -> Command {
        let mut parts = split(command).into_iter();
        let program = parts.next().unwrap_or_default();

        Command::new(program, parts.collect())
    }

    /// Run a text in the shell of the system: `sh -c` on Unix and `cmd /C` on Windows.
    ///
    /// The shell reads `&&`, `|` and variables. Never put in it a text that came from a
    /// user: it could run any program. Use [`Exec::command`] for that.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let output = Exec::shell("ls && cat README.md").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn shell(command: &str) -> Command {
        if cfg!(windows) {
            return Command::new(
                "cmd".to_string(),
                vec!["/C".to_string(), command.to_string()],
            );
        }

        Command::new(
            "sh".to_string(),
            vec!["-c".to_string(), command.to_string()],
        )
    }

    /// Add crates to the project with `cargo add`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// Exec::install(["athenna-mail"]).await?;
    /// Exec::install(["fake"]).arg("--dev").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn install<I, S>(libraries: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut args = vec!["add".to_string()];

        args.extend(libraries.into_iter().map(Into::into));
        Command::new("cargo".to_string(), args)
    }

    /// Run a command of this same application, as `migration:run`. Its output goes to
    /// the terminal, so `stdout` and `stderr` are empty.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// Exec::artisan(["migration:run", "--force"]).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn artisan<I, S>(args: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let program = std::env::current_exe()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        let mut command = Command::new(program, args.into_iter().map(Into::into).collect());

        command.inherit = true;
        command
    }
}

impl Command {
    fn new(program: String, args: Vec<String>) -> Self {
        Self {
            program,
            args,
            cwd: None,
            envs: Vec::new(),
            input: None,
            reject: true,
            timeout: None,
            inherit: false,
        }
    }

    /// Add one more argument, as it is: spaces and quotes are part of it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// Exec::command("git commit -m").arg("fix: the name of the user").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    /// Run the program in another folder. By default it is the folder where the program
    /// runs.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// Exec::command("cargo build").cwd(Path::pwd("app")).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn cwd(mut self, folder: impl AsRef<StdPath>) -> Self {
        self.cwd = Some(folder.as_ref().to_path_buf());
        self
    }

    /// Set an environment variable for the program, besides the ones it inherits.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// Exec::command("cargo test").env("RUST_LOG", "debug").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.envs.push((key.into(), value.into()));
        self
    }

    /// Send a text to the input of the program.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let output = Exec::command("wc -l").input("a\nb\n").await?;
    ///
    /// assert_eq!(output.stdout.trim(), "2");
    /// # Ok(())
    /// # }
    /// ```
    pub fn input(mut self, input: impl Into<Vec<u8>>) -> Self {
        self.input = Some(input.into());
        self
    }

    /// Whether an exit code that is not 0 is an error. It is `true` by default; with
    /// `false`, the output comes back with its `exit_code`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let output = Exec::shell("exit 3").reject(false).await?;
    ///
    /// assert_eq!(output.exit_code, Some(3));
    /// # Ok(())
    /// # }
    /// ```
    pub fn reject(mut self, reject: bool) -> Self {
        self.reject = reject;
        self
    }

    /// Stop the program when it takes longer than this, and fail with
    /// [`CommonError::Timeout`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// Exec::command("cargo build").timeout(5.minutes()).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    async fn run(self) -> Result<CommandOutput, CommonError> {
        let program = match self.cwd.as_deref() {
            Some(cwd) => match find_program(&self.program, cwd, &self.envs) {
                Program::Found(path) => path,
                Program::Missing => {
                    let error = std::io::Error::from(std::io::ErrorKind::NotFound);

                    return Err(CommonError::io(StdPath::new(&self.program), &error));
                }
                Program::AsWritten => PathBuf::from(&self.program),
            },
            None => PathBuf::from(&self.program),
        };
        let mut command = tokio::process::Command::new(&program);
        let piped = || {
            if self.inherit {
                Stdio::inherit()
            } else {
                Stdio::piped()
            }
        };

        command
            .args(&self.args)
            .envs(self.envs.iter().map(|(key, value)| (key, value)))
            .stdin(if self.input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(piped())
            .stderr(piped())
            .kill_on_drop(true);

        if self.inherit {
            command.stdin(Stdio::inherit());
        }

        if let Some(cwd) = &self.cwd {
            command.current_dir(cwd);
        }

        let program = StdPath::new(&self.program);
        let mut child = command
            .spawn()
            .map_err(|error| CommonError::io(program, &error))?;

        let stdin = child.stdin.take();
        let input = self.input.unwrap_or_default();
        // The input is written while the output is read, so a large one cannot block both.
        let write = async move {
            if let Some(mut stdin) = stdin {
                // A program that ends without reading its input is not an error.
                let _ = stdin.write_all(&input).await;
            }
        };
        let wait = async {
            futures_util::future::join(write, child.wait_with_output())
                .await
                .1
        };
        let output = match self.timeout {
            Some(timeout) => tokio::time::timeout(timeout, wait)
                .await
                .map_err(|_| CommonError::Timeout(timeout))?,
            None => wait.await,
        }
        .map_err(|error| CommonError::io(program, &error))?;

        let output = CommandOutput {
            stdout: text(output.stdout),
            stderr: text(output.stderr),
            exit_code: output.status.code(),
        };

        if self.reject && output.exit_code != Some(0) {
            return Err(CommonError::CommandFailed {
                program: name(&self.program),
                exit_code: output.exit_code,
                stderr: output.stderr,
            });
        }

        Ok(output)
    }
}

impl IntoFuture for Command {
    type Output = Result<CommandOutput, CommonError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.run())
    }
}

/// Where the program of a command with another working folder is.
enum Program {
    /// The whole path, found in `PATH`.
    Found(PathBuf),
    /// No folder of `PATH` has it.
    Missing,
    /// A path such as `./run.sh`, or no `PATH`: Rust starts it as it was written.
    AsWritten,
}

/// Find the program of a command with another working folder in `PATH`.
///
/// With another working folder and a relative folder in `PATH`, such as `bin` or
/// `node_modules/.bin`, Rust may start the program twice on macOS: once from the folder of
/// the parent, and once from the new one. Finding it here, as `execvp` would after
/// changing the folder, gives Rust a whole path, which it starts once.
#[cfg(unix)]
fn find_program(program: &str, cwd: &StdPath, envs: &[(String, String)]) -> Program {
    use std::os::unix::fs::PermissionsExt;

    let path = envs
        .iter()
        .rev()
        .find(|(key, _)| key == "PATH")
        .map(|(_, value)| value.into())
        .or_else(|| std::env::var_os("PATH"));
    // The child starts in `cwd`, so a relative `cwd` is relative to this program.
    let cwd = match std::env::current_dir() {
        Ok(here) => here.join(cwd),
        Err(_) => return Program::AsWritten,
    };
    let Some(path) = path.filter(|_| !program.contains('/')) else {
        return Program::AsWritten;
    };

    std::env::split_paths(&path)
        .map(|folder| cwd.join(folder).join(program))
        .find(|candidate| {
            std::fs::metadata(candidate)
                .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
        })
        .map_or(Program::Missing, Program::Found)
}

#[cfg(not(unix))]
fn find_program(_: &str, _: &StdPath, _: &[(String, String)]) -> Program {
    Program::AsWritten
}

/// The words of a command, split by spaces. `\ ` is a space inside a word.
fn split(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut characters = command.trim().chars().peekable();

    while let Some(character) = characters.next() {
        match character {
            '\\' if characters.peek() == Some(&' ') => {
                word.push(' ');
                characters.next();
            }
            ' ' => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            other => word.push(other),
        }
    }

    if !word.is_empty() {
        words.push(word);
    }

    words
}

/// The text of an output, without the last line break.
fn text(bytes: Vec<u8>) -> String {
    let text = String::from_utf8_lossy(&bytes);

    text.strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(&text)
        .to_string()
}

/// The name of a program, without the folders before it.
fn name(program: &str) -> String {
    StdPath::new(program).file_name().map_or_else(
        || program.to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}
