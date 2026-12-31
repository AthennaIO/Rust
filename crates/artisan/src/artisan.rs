use std::future::{Future, IntoFuture};
use std::io::Write;
use std::pin::Pin;
use std::process::ExitCode;

use athenna_common::{IndexMap, Result};
use athenna_config::{App, Config, Env};

use crate::child::CallInChild;
use crate::route::{self, Route, RouteCommand};
use crate::spec::{COMMANDS, Input, Registration};
use crate::{ArtisanError, boot, handler, help, helpers, parser, split};

/// Run the commands of the application.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::prelude::*;
/// use athenna_common::prelude::*;
///
/// /// Greet somebody.
/// #[command("greet")]
/// struct Greet {
///     /// Who to greet.
///     #[argument]
///     name: String,
/// }
///
/// impl Command for Greet {
///     async fn handle(&mut self) -> Result<()> {
///         self.logger.success(format!("Hello, {}!", self.name));
///
///         Ok(())
///     }
/// }
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<()> {
/// assert!(Artisan::has_command("greet"));
///
/// Artisan::call("greet 'Ana Lima'").await?;
/// # Ok(())
/// # }
/// ```
pub struct Artisan;

impl Artisan {
    /// Read the arguments of the program and run the command they name. It shows the help
    /// or the error, and gives the exit code for `main`.
    ///
    /// The first argument is the program, as in `std::env::args()`. `.version("1.2.0")`
    /// sets what `-v` shows; without it, `app.version`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_artisan::prelude::*;
    /// use std::process::ExitCode;
    ///
    /// #[tokio::main(flavor = "current_thread")]
    /// async fn main() -> ExitCode {
    ///     Artisan::parse(std::env::args()).version(env!("CARGO_PKG_VERSION")).await
    /// }
    /// ```
    pub fn parse<S: Into<String>>(arguments: impl IntoIterator<Item = S>) -> Parse {
        Parse {
            arguments: arguments.into_iter().map(Into::into).collect(),
            version: None,
            display_name: None,
        }
    }

    /// Run a command in this process, as it would be typed after the name of the program.
    /// The text is split as a shell does, so quotes keep spaces.
    ///
    /// It gives the error of the command, without showing it. The settings of the command
    /// (`load_app`, `stay_alive` and `env`) are skipped, unless `.with_settings()`.
    ///
    /// # Errors
    ///
    /// Fails with the error of the command, or with [`ArtisanError`] when the text does not
    /// name a command or its arguments are not right.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<()> {
    /// let error = Artisan::call("nope").await.unwrap_err();
    ///
    /// assert_eq!(error.to_string(), "unknown command `nope`");
    /// # Ok(())
    /// # }
    /// ```
    pub fn call(command: impl Into<String>) -> Call {
        Call {
            text: command.into(),
            with_settings: false,
        }
    }

    /// Run a command in another process of the application, without a shell, and give
    /// what it wrote and its exit code. The text is split as a shell does.
    ///
    /// The process is this same program, or, in a test of `tests/`, the binary that Cargo
    /// built for the package; `.path()` changes it. It receives the variables that Athenna
    /// read, as `APP_ENV`. Its standard input is empty, unless `.input()`.
    ///
    /// # Errors
    ///
    /// Fails when the quotes of the text are not closed, or when the program cannot start.
    /// In a test without a binary of the application, as a test of `src/`, it fails with
    /// `E_NO_BINARY` unless `.path()`. A command that fails is not an error: its exit code
    /// tells it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_artisan::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # async fn run() -> Result<()> {
    /// let output = Artisan::call_in_child("migration:run --force").await?;
    ///
    /// if output.exit_code != Some(0) {
    ///     println!("{}", output.stderr);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn call_in_child(command: impl Into<String>) -> CallInChild {
        CallInChild::new(command.into())
    }

    /// Write a command as a function. Its arguments and options come after it, as
    /// signatures: `<name>`, `[name]`, `--force` or `--level <level>`. Each change counts
    /// at once.
    ///
    /// Write the routes before [`Artisan::parse()`], as in `main`, or, in an application, in
    /// a function with `#[routes(console)]` of `athenna-core`: a route written by a provider
    /// comes too late to be found. A mistake in a route, as a signature that is
    /// not right, stops `Artisan::parse()` with `E_INVALID_ROUTE`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> athenna_common::Result<()> {
    /// Artisan::route("greet", async |command| {
    ///     let name: String = command.argument("name")?;
    ///     let loud: bool = command.option("loud")?;
    ///     let text = format!("Hello, {name}!");
    ///
    ///     command.logger.success(if loud { text.to_uppercase() } else { text });
    ///
    ///     Ok(())
    /// })
    /// .description("Greet somebody.")
    /// .argument("<name>", "Who to greet.")
    /// .option("-l, --loud", "Say it loud.");
    ///
    /// Artisan::call("greet Ana --loud").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn route<F, Fut>(name: &str, handler: F) -> Route
    where
        F: Fn(RouteCommand) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Route::new(name, handler)
    }

    /// Tell if a command has this name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::prelude::*;
    ///
    /// assert!(Artisan::has_command("list"));
    /// assert!(!Artisan::has_command("nope"));
    /// ```
    pub fn has_command(name: &str) -> bool {
        COMMANDS
            .iter()
            .any(|registration| registration.spec.name == name)
            || route::has(name)
    }

    /// The commands of a group, as `make` for `make:controller`, with what they take and
    /// their description, sorted by name. An empty group gives every command.
    ///
    /// # Errors
    ///
    /// Fails when two commands of the project have the same name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # fn main() -> Result<()> {
    /// let commands = Artisan::commands_info("")?;
    ///
    /// assert_eq!(commands["list <alias>"], "List all commands available of the alias.");
    /// assert!(Artisan::commands_info("nope")?.is_empty());
    /// # Ok(())
    /// # }
    /// ```
    pub fn commands_info(alias: &str) -> Result<IndexMap<String, String>> {
        let prefix = format!("{alias}:");

        Ok(commands()?
            .into_iter()
            .filter(|registration| alias.is_empty() || registration.spec.name.starts_with(&prefix))
            .map(|registration| {
                (
                    help::signature(registration.spec),
                    registration.spec.description.to_string(),
                )
            })
            .collect())
    }
}

/// [`Artisan::parse()`], with its options. `.await` runs it.
#[must_use = "it does nothing until `.await`"]
pub struct Parse {
    arguments: Vec<String>,
    version: Option<String>,
    display_name: Option<String>,
}

impl Parse {
    /// The version that `-v` shows, as `env!("CARGO_PKG_VERSION")`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_artisan::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// let code = Artisan::parse(["app", "-v"]).version("1.2.0").await;
    /// # }
    /// ```
    pub fn version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    /// The name of the application, written in big letters of many colors above the help.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_artisan::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// let code = Artisan::parse(std::env::args()).display_name("Acme").await;
    /// # }
    /// ```
    pub fn display_name(mut self, name: impl Into<String>) -> Self {
        self.display_name = Some(name.into());
        self
    }
}

impl IntoFuture for Parse {
    type Output = ExitCode;
    type IntoFuture = Pin<Box<dyn Future<Output = ExitCode> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let code = run(
                self.arguments,
                self.version,
                self.display_name,
                Box::new(std::io::stdout()),
                Box::new(std::io::stderr()),
            )
            .await;

            // The channels that write on threads of their own, as files and webhooks,
            // finish before the program ends.
            athenna_logger::Log::flush();

            ExitCode::from(code)
        })
    }
}

/// [`Artisan::call()`], with its options. `.await` runs it.
#[must_use = "it does nothing until `.await`"]
pub struct Call {
    text: String,
    with_settings: bool,
}

impl Call {
    /// Also apply the settings of the command: `env`, `load_app` and `stay_alive`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<()> {
    /// assert!(Artisan::call("list").with_settings().await.is_err());
    /// # Ok(())
    /// # }
    /// ```
    pub fn with_settings(mut self) -> Self {
        self.with_settings = true;
        self
    }
}

impl IntoFuture for Call {
    type Output = Result<()>;
    type IntoFuture = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let commands = commands()?;
            let arguments = split::split(&self.text)?;

            match parser::parse(&commands, &arguments).map_err(|mistake| mistake.error)? {
                parser::Parsed::Nothing => Err(ArtisanError::InvalidArguments {
                    command: None,
                    message: "the text does not name a command".to_string(),
                }
                .into()),
                parser::Parsed::Help(registration) => {
                    let text = match registration {
                        Some(registration) => help::command(registration.spec, &program_name(None)),
                        None => help::program(&commands, &program_name(None)),
                    };

                    std::io::stdout().lock().write_all(text.as_bytes())?;

                    Ok(())
                }
                parser::Parsed::Version => {
                    writeln!(std::io::stdout().lock(), "{}", Config::get::<App>().version)?;

                    Ok(())
                }
                parser::Parsed::Run {
                    registration,
                    input,
                    env,
                } => {
                    if !self.with_settings {
                        return (registration.run)(input).await;
                    }

                    execute(registration, input, env).await
                }
            }
        })
    }
}

/// Read the arguments, run the command and give the exit code. Only the tests of
/// `artisan` choose where the text goes.
#[doc(hidden)]
pub async fn run(
    arguments: Vec<String>,
    version: Option<String>,
    display_name: Option<String>,
    mut out: Box<dyn Write + Send>,
    mut err: Box<dyn Write + Send>,
) -> u8 {
    let program = program_name(arguments.first().map(String::as_str));
    let arguments: Vec<String> = arguments.into_iter().skip(1).collect();
    let commands = match commands() {
        Ok(commands) => commands,
        Err(error) => {
            let _ = writeln!(err, "error: {error}");

            return 1;
        }
    };

    let parsed = match parser::parse(&commands, &arguments) {
        Ok(parsed) => parsed,
        Err(mistake) => {
            let help = match mistake.command {
                Some(registration) => format!("\n{}", help::command(registration.spec, &program)),
                None => String::new(),
            };
            let suggestion = match &mistake.error {
                ArtisanError::UnknownCommand {
                    suggestion: Some(suggestion),
                    ..
                } => {
                    format!("\n(Did you mean `{suggestion}`?)")
                }
                _ => String::new(),
            };
            let _ = write!(err, "error: {}{suggestion}\n{help}", mistake.error);

            return 1;
        }
    };

    let banner = display_name
        .map(|name| format!("{}\n", helpers::figlet::rainbow(&name)))
        .unwrap_or_default();

    match parsed {
        parser::Parsed::Nothing => {
            let _ = err.write_all(banner.as_bytes());
            let _ = err.write_all(help::program(&commands, &program).as_bytes());

            1
        }
        parser::Parsed::Help(registration) => {
            let text = match registration {
                Some(registration) => help::command(registration.spec, &program),
                None => format!("{banner}{}", help::program(&commands, &program)),
            };
            let _ = out.write_all(text.as_bytes());

            0
        }
        parser::Parsed::Version => {
            let version = version.unwrap_or_else(|| Config::get::<App>().version.clone());
            let _ = writeln!(out, "{version}");

            0
        }
        parser::Parsed::Run {
            registration,
            input,
            env,
        } => match execute(registration, input, env).await {
            Ok(()) => 0,
            // As a shell does after Ctrl+C: the user knows why it stopped.
            Err(error) if error.code == "E_PROMPT_CANCELLED" => 130,
            Err(error) => {
                handler::handle(&error).await;

                1
            }
        },
    }
}

/// Run a command with its settings: `APP_ENV`, the hook before it (the providers of
/// `load_app`), the command, the wait of `stay_alive` and the hook after it.
async fn execute(
    registration: &'static Registration,
    input: Input,
    env: Option<String>,
) -> Result<()> {
    apply_env(registration, env);

    let result = match (boot::hooks().before)(registration.spec).await {
        Ok(()) => (registration.run)(input).await,
        Err(error) => Err(error),
    };

    settle(registration, result).await
}

/// `APP_ENV` from `--env`, or from the setting `env` when nothing else gave one.
fn apply_env(registration: &Registration, env: Option<String>) {
    let given = athenna_config::env::<String, _>("APP_ENV", String::new());

    // The boot of `core` may have chosen it already: setting it again would clear the
    // configuration that the boot loaded.
    if let Some(wanted) = wanted(registration, env, &given)
        && wanted != given
    {
        Env::set("APP_ENV", wanted);
    }
}

fn wanted(registration: &Registration, env: Option<String>, given: &str) -> Option<String> {
    match (env, registration.spec.env) {
        (Some(env), _) => Some(env),
        (None, Some(env)) if given.is_empty() => Some(env.to_string()),
        _ => None,
    }
}

/// The `APP_ENV` that the command of the arguments asks for, found before the application
/// starts, so its boot reads the right `.env`. The arguments come without the name of the
/// program. It writes nothing: `None` when they name no command or have a mistake, which the
/// run of the command reports later.
#[doc(hidden)]
pub fn wanted_env(arguments: &[String]) -> Option<String> {
    let commands = commands().ok()?;
    let parser::Parsed::Run {
        registration, env, ..
    } = parser::parse(&commands, arguments).ok()?
    else {
        return None;
    };
    let given = athenna_config::env::<String, _>("APP_ENV", String::new());

    wanted(registration, env, &given)
}

/// Wait for `stay_alive`, then run what comes after the command, keeping the first error.
async fn settle(registration: &'static Registration, result: Result<()>) -> Result<()> {
    let result = match result {
        Ok(()) if registration.spec.stay_alive => boot::wait_for_signal().await,
        other => other,
    };
    let after = (boot::hooks().after)(registration.spec).await;

    result.and(after)
}

/// The name of the program, as the help shows it.
fn program_name(first: Option<&str>) -> String {
    first
        .map(std::path::Path::new)
        .and_then(std::path::Path::file_stem)
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("artisan")
        .to_string()
}

/// Every command, sorted by name. A command of the project replaces the one of Athenna with
/// the same name, and two of the project with the same name are an error.
pub(crate) fn commands() -> Result<Vec<&'static Registration>, ArtisanError> {
    let mut found: Vec<&'static Registration> = Vec::new();

    for registration in COMMANDS.iter().chain(route::registrations()?) {
        let name = registration.spec.name;

        match found.iter().position(|other| other.spec.name == name) {
            None => found.push(registration),
            Some(index) => {
                let other = found[index];

                match (is_athenna(other), is_athenna(registration)) {
                    (true, false) => found[index] = registration,
                    (false, true) => {}
                    _ => {
                        let mut paths = [(other.path)(), (registration.path)()];

                        paths.sort_unstable();

                        return Err(ArtisanError::DuplicatedCommand {
                            name: name.to_string(),
                            first: paths[0].to_string(),
                            second: paths[1].to_string(),
                        });
                    }
                }
            }
        }
    }

    found.sort_by_key(|registration| registration.spec.name);

    Ok(found)
}

fn is_athenna(registration: &Registration) -> bool {
    (registration.path)().starts_with("athenna_")
}
