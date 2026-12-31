//! `Ignite`, which starts the applications.

use std::fmt::{self, Debug, Formatter};
use std::future::{Future, IntoFuture};
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};

use athenna_artisan::__private::{Hooks, Running, Spec, set_hooks};
use athenna_common::{Exception, Result};
use athenna_ioc::Application;

use crate::{boot, entry, providers, signal};

/// The options of [`Ignite`], which the command `serve` and the commands with `load_app`
/// keep using.
#[derive(Debug, Clone, Default)]
pub(crate) struct Options {
    boot_logs: Option<bool>,
    shutdown_logs: Option<bool>,
    display_name: Option<String>,
}

impl Options {
    /// The logs of the boot: on for a server, a worker or the scheduler, off for a command.
    fn boot_logs(&self, applications: &[Application]) -> bool {
        self.boot_logs.unwrap_or_else(|| !is_console(applications))
    }

    fn shutdown_logs(&self, applications: &[Application]) -> bool {
        self.shutdown_logs
            .unwrap_or_else(|| !is_console(applications))
    }
}

fn is_console(applications: &[Application]) -> bool {
    applications.is_empty() || applications == [Application::Console]
}

static OPTIONS: Mutex<Option<Options>> = Mutex::new(None);

fn remember(options: &Options) {
    *OPTIONS.lock().unwrap_or_else(PoisonError::into_inner) = Some(options.clone());
}

/// The options of the `Ignite` of the program, for the command `serve`.
#[cfg_attr(not(feature = "http"), allow(dead_code))]
pub(crate) fn remembered() -> Options {
    OPTIONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_default()
}

/// Start the application: read `.env` and the configuration, register the routes, run the
/// providers, and then the console, the HTTP server or both.
///
/// The options come first, then the application. `.await` runs it until it ends: a
/// command ends alone, a server at Ctrl+C or SIGTERM.
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
/// use athenna_core::prelude::*;
///
/// #[athenna_core::main]
/// async fn main() -> Result<()> {
///     Ignite::new().console().await
/// }
/// ```
#[must_use = "the application only starts with `.await`"]
#[derive(Default)]
pub struct Ignite {
    options: Options,
    applications: Vec<Application>,
    #[cfg(feature = "http")]
    http: crate::http::HttpOptions,
}

impl Debug for Ignite {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Ignite")
            .field("options", &self.options)
            .field("applications", &self.applications)
            .finish_non_exhaustive()
    }
}

impl Ignite {
    /// A new application, with the default options.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_core::prelude::*;
    ///
    /// let ignite = Ignite::new().boot_logs(false);
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Write, or not, a log for each provider that booted, and one when the server
    /// listens. On by default for a server, a worker and the scheduler, off for commands.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_core::prelude::*;
    ///
    /// let ignite = Ignite::new().boot_logs(false);
    /// ```
    pub fn boot_logs(mut self, on: bool) -> Self {
        self.options.boot_logs = Some(on);
        self
    }

    /// Write, or not, a log for each provider that shut down. On by default for a server,
    /// a worker and the scheduler, off for commands.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_core::prelude::*;
    ///
    /// let ignite = Ignite::new().shutdown_logs(false);
    /// ```
    pub fn shutdown_logs(mut self, on: bool) -> Self {
        self.options.shutdown_logs = Some(on);
        self
    }

    /// The title that the help of the console shows in big letters, as `Athenna`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_core::prelude::*;
    ///
    /// let ignite = Ignite::new().display_name("Orders");
    /// ```
    pub fn display_name(mut self, name: impl Into<String>) -> Self {
        self.options.display_name = Some(name.into());
        self
    }

    /// Run the command of the arguments of the program, as `./app serve` or
    /// `./app route:list`. The providers of the console run only for a command with
    /// `load_app`.
    ///
    /// A command that fails writes its error, and `#[athenna::main]` exits with its code.
    ///
    /// # Errors
    ///
    /// When `.env` or the configuration has a mistake, and with `E_COMMAND_EXIT` when the
    /// command failed.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::prelude::*;
    /// use athenna_core::prelude::*;
    ///
    /// #[athenna_core::main]
    /// async fn main() -> Result<()> {
    ///     Ignite::new().display_name("Orders").console().await
    /// }
    /// ```
    pub fn console(self) -> Console {
        Console {
            options: self.options,
        }
    }

    /// Start the application without running anything: `.env`, the configuration, the
    /// routes and the providers, as a script needs. With no application chosen, every
    /// provider runs. `#[athenna::main]` shuts them down when `main` ends.
    ///
    /// # Errors
    ///
    /// When `.env`, the configuration or a provider fails.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::prelude::*;
    /// use athenna_core::prelude::*;
    ///
    /// #[athenna_core::main]
    /// async fn main() -> Result<()> {
    ///     Ignite::new().fire().await?;
    ///
    ///     // Every service is ready here.
    ///     Ok(())
    /// }
    /// ```
    pub fn fire(self) -> Fire {
        Fire { ignite: self }
    }

    /// The application of the command `serve`, with the options of the program.
    #[cfg(feature = "http")]
    pub(crate) fn with(options: Options, applications: Vec<Application>) -> Self {
        Self {
            options,
            applications,
            http: crate::http::HttpOptions::default(),
        }
    }

    #[cfg_attr(not(feature = "http"), allow(dead_code))]
    pub(crate) fn add(mut self, application: Application) -> Self {
        if !self.applications.contains(&application) {
            self.applications.push(application);
        }

        self
    }

    #[cfg(feature = "http")]
    pub(crate) fn http_mut(&mut self) -> &mut crate::http::HttpOptions {
        &mut self.http
    }

    #[cfg(feature = "aws-lambda")]
    pub(crate) fn applications(&self) -> &[Application] {
        &self.applications
    }

    #[cfg(feature = "aws-lambda")]
    pub(crate) fn options(&self) -> &Options {
        &self.options
    }

    async fn run(self) -> Result<()> {
        if self.applications.is_empty() {
            return Err(Exception::new("There is no application to start.")
                .code("E_NO_APPLICATION")
                .help("Choose one, as `Ignite::new().http_server()`, or use `.fire()`."));
        }

        #[cfg(feature = "aws-lambda")]
        if self.http.aws_lambda {
            return crate::http::lambda(self).await;
        }

        start(&self.options, &self.applications).await?;

        let result = self.serve().await;
        let stopped = providers::stop(self.options.shutdown_logs(&self.applications)).await;

        result.and(stopped)
    }

    /// Start each application, wait for a signal, and stop each one.
    async fn serve(&self) -> Result<()> {
        #[cfg(feature = "http")]
        if self.applications.contains(&Application::Http) {
            crate::http::listen(&self.http, self.options.boot_logs(&self.applications)).await?;
        }

        let waited = signal::wait().await;

        signal::exit_on_second();

        #[cfg(feature = "http")]
        athenna_http::Server::close().await;

        waited
    }
}

impl IntoFuture for Ignite {
    type Output = Result<()>;
    type IntoFuture = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.run())
    }
}

/// [`Ignite::console()`]. `.await` runs the command.
#[must_use = "the command only runs with `.await`"]
#[derive(Debug)]
pub struct Console {
    options: Options,
}

impl IntoFuture for Console {
    type Output = Result<()>;
    type IntoFuture = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            remember(&self.options);
            set_hooks(Hooks { before, after });

            load(&[Application::Console])?;

            let run = athenna_artisan::__private::run(
                std::env::args().collect(),
                None,
                self.options.display_name,
                Box::new(std::io::stdout()),
                Box::new(std::io::stderr()),
            );

            // After a write, the reads of the command stay on the primary database.
            #[cfg(feature = "database")]
            let run = athenna_database::__private::sticky(run);

            let code = run.await;

            match code {
                0 => Ok(()),
                code => Err(entry::exited(code)),
            }
        })
    }
}

/// [`Ignite::fire()`]. `.await` starts the application.
#[must_use = "the application only starts with `.await`"]
#[derive(Debug)]
pub struct Fire {
    ignite: Ignite,
}

impl IntoFuture for Fire {
    type Output = Result<()>;
    type IntoFuture = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let ignite = self.ignite;

            start(&ignite.options, &ignite.applications).await
        })
    }
}

/// The boot, with the providers of the applications.
pub(crate) async fn start(options: &Options, applications: &[Application]) -> Result<()> {
    load(applications)?;
    providers::start(applications, options.boot_logs(applications)).await
}

/// Everything before the providers.
fn load(applications: &[Application]) -> Result<()> {
    boot::prepare(None, false)?;
    boot::load(applications)
}

/// Before a command: the providers of the console, with `load_app`.
fn before(spec: &'static Spec) -> Running {
    Box::pin(async move {
        if !spec.load_app {
            return Ok(());
        }

        let options = remembered();

        providers::start(
            &[Application::Console],
            options.boot_logs(&[Application::Console]),
        )
        .await
    })
}

/// After a command, and after the wait of `stay_alive`: the shutdown of the providers.
fn after(spec: &'static Spec) -> Running {
    Box::pin(async move {
        if spec.stay_alive {
            signal::exit_on_second();
        }

        if !spec.load_app {
            return Ok(());
        }

        providers::stop(remembered().shutdown_logs(&[Application::Console])).await
    })
}
