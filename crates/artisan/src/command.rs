use std::future::Future;

use athenna_common::Result;
use athenna_logger::Log;
use serde::Serialize;

use crate::helpers::{
    Action, Column, DOTS, Instruction, PromiseSpinner, Spinner, Sticker, Table, Task, figlet,
};
use crate::output;
use crate::prompt::CommandPrompt;

/// What a command does, written for a struct with `#[command]`.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::prelude::*;
/// use athenna_common::prelude::*;
///
/// /// Say hello.
/// #[command("hello")]
/// struct Hello;
///
/// impl Command for Hello {
///     async fn handle(&mut self) -> Result<()> {
///         self.logger.info("Hello!");
///
///         Ok(())
///     }
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a command",
    note = "write `impl Command for {Self} {{ async fn handle(&mut self) -> Result<()> {{ .. }} }}`"
)]
pub trait Command: Send + 'static {
    /// Do the work of the command. An error ends the program with the exit code 1.
    ///
    /// # Errors
    ///
    /// The error of the command, which `artisan` shows.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// /// Fail on purpose.
    /// #[command("fail")]
    /// struct Fail;
    ///
    /// impl Command for Fail {
    ///     async fn handle(&mut self) -> Result<()> {
    ///         Err(Exception::new("it failed"))
    ///     }
    /// }
    /// ```
    fn handle(&mut self) -> impl Future<Output = Result<()>> + Send;
}

/// What every command reaches as `self.logger` and `self.prompt`, without a field of its own.
///
/// `#[command]` makes the struct reach this value, as an object of JavaScript reaches the
/// properties of its class. A field of the command with the same name comes first.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::prelude::*;
/// use athenna_common::prelude::*;
///
/// /// Greet.
/// #[command("greet")]
/// struct Greet;
///
/// impl Command for Greet {
///     async fn handle(&mut self) -> Result<()> {
///         self.logger.success("Hello!");
///
///         Ok(())
///     }
/// }
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub struct Context {
    /// Writes to the channel `console` of the configuration, or to a plain terminal when
    /// the project has no such channel.
    pub logger: CommandLogger,
    /// Asks the user in the terminal, or reads the standard input without one.
    pub prompt: CommandPrompt,
}

static CONTEXT: Context = Context {
    logger: CommandLogger(()),
    prompt: CommandPrompt(()),
};

impl Context {
    /// The value that every command reaches. Only `#[command]` uses it.
    #[doc(hidden)]
    pub fn shared() -> &'static Self {
        &CONTEXT
    }
}

/// The logger of a command, as `self.logger`.
///
/// It looks the channel up on each call, so a change of the configuration counts at once.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::prelude::*;
/// use athenna_common::prelude::*;
///
/// /// Check the database.
/// #[command("db:check")]
/// struct Check;
///
/// impl Command for Check {
///     async fn handle(&mut self) -> Result<()> {
///         self.logger.warn("The database is slow");
///
///         Ok(())
///     }
/// }
/// ```
#[derive(Debug)]
pub struct CommandLogger(());

macro_rules! levels {
    ($($level:ident, $variant:ident: $what:literal;)*) => {
        impl CommandLogger {
            $(
                #[doc = concat!("Write ", $what)]
                ///
                /// # Examples
                ///
                /// ```
                /// use athenna_artisan::CommandLogger;
                ///
                /// // In a command, it is `self.logger`.
                /// fn report(logger: &CommandLogger) {
                #[doc = concat!("    logger.", stringify!($level), "(\"The text\");")]
                /// }
                /// ```
                pub fn $level(&self, message: impl Serialize) {
                    #[cfg(feature = "testing")]
                    if crate::fake::level(athenna_logger::Level::$variant, &message) {
                        return;
                    }

                    Log::channel_or_vanilla("console").$level(message);
                }
            )*
        }
    };
}

levels! {
    trace, Trace: "the smallest details.";
    debug, Debug: "details that help to find a problem.";
    info, Info: "what is happening.";
    success, Success: "something that went well.";
    warn, Warn: "something that may become a problem.";
    error, Error: "something that failed.";
    fatal, Fatal: "something that stops the application.";
}

impl CommandLogger {
    /// Write a text without a level, in `stdout`. `({bold,green} text)` paints a part.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// // In a command, it is `self.logger`.
    /// fn title(logger: &CommandLogger) {
    ///     logger.simple("({bold,green} [ SEEDING DATABASE ])\n");
    /// }
    /// ```
    pub fn simple(&self, text: impl AsRef<str>) {
        output::simple(text.as_ref());
    }

    /// Write a text over the last one written by `update()`, as a counter that changes in
    /// place. Out of a terminal, each text goes in a line of its own.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn progress(logger: &CommandLogger) {
    ///     for done in 1..=3 {
    ///         logger.update(format!("{done} of 3 files"));
    ///     }
    /// }
    /// ```
    pub fn update(&self, text: impl AsRef<str>) {
        output::update(text.as_ref());
    }

    /// Write a text in big letters of many colors.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn welcome(logger: &CommandLogger) {
    ///     logger.rainbow("Athenna");
    /// }
    /// ```
    pub fn rainbow(&self, text: impl AsRef<str>) {
        output::simple(&format!("{}\n", figlet::rainbow(text.as_ref())));
    }

    /// A spinner in `stderr`, which starts with `start()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn download(logger: &CommandLogger) {
    ///     let spinner = logger.spinner("Downloading");
    ///
    ///     spinner.start();
    ///     spinner.text("Downloaded").succeed();
    /// }
    /// ```
    pub fn spinner(&self, text: impl Into<String>) -> Spinner {
        Spinner::new(text, DOTS)
    }

    /// A spinner while a future runs. `.await` runs the future and gives its result.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    /// use athenna_common::prelude::*;
    ///
    /// async fn run(logger: &CommandLogger) -> Result<()> {
    ///     logger
    ///         .promise_spinner(async { Ok::<_, Exception>(()) })
    ///         .text("Running the migrations")
    ///         .await
    /// }
    /// ```
    pub fn promise_spinner<F>(&self, future: F) -> PromiseSpinner<F> {
        PromiseSpinner::new(future)
    }

    /// A table with borders.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn routes(logger: &CommandLogger) {
    ///     logger.table().head(["Method", "Route"]).row(["GET", "/users"]).render();
    /// }
    /// ```
    pub fn table(&self) -> Table {
        Table::new()
    }

    /// Values in columns, without borders: a map gives `KEY` and `VALUE`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    /// use serde_json::json;
    ///
    /// fn info(logger: &CommandLogger) {
    ///     logger.column(json!({ "name": "Ana", "city": "Lima" })).render();
    /// }
    /// ```
    pub fn column(&self, data: impl Serialize) -> Column {
        Column::new(data)
    }

    /// Lines that say what happened to something, as `CREATE: src/user.rs`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn created(logger: &CommandLogger) {
    ///     logger.action("create").succeeded("src/models/user.rs");
    /// }
    /// ```
    pub fn action(&self, name: impl Into<String>) -> Action {
        Action::new(name)
    }

    /// A box of steps, each one with `❯`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn next_steps(logger: &CommandLogger) {
    ///     logger.instruction().head("Next steps").add("cd my-app").render();
    /// }
    /// ```
    pub fn instruction(&self) -> Instruction {
        Instruction::new()
    }

    /// A box with a title and lines.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn ready(logger: &CommandLogger) {
    ///     logger.sticker().head("Athenna").add("http://localhost:3000").render();
    /// }
    /// ```
    pub fn sticker(&self) -> Sticker {
        Sticker::new()
    }

    /// Steps that run one after the other, each with a spinner.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    /// use athenna_common::prelude::*;
    ///
    /// async fn build(logger: &CommandLogger) -> Result<()> {
    ///     logger.task().add_promise("Compile", async || Ok(())).run().await
    /// }
    /// ```
    pub fn task<'a>(&self) -> Task<'a> {
        Task::new()
    }

    /// Keep what the commands write in memory, without colors, to check it in a test. It
    /// counts for the whole program, from now on.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandLogger;
    ///
    /// let logger = CommandLogger::fake();
    ///
    /// // A command writes `self.logger.success("Saved")`.
    /// # athenna_artisan::Context::shared().logger.success("Saved");
    /// logger.assert_logged("[  success  ] Saved");
    /// ```
    #[cfg(feature = "testing")]
    pub fn fake() -> crate::fake::LoggerFake {
        crate::fake::LoggerFake::start()
    }
}
