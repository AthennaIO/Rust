use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use athenna_common::Exception;
use athenna_config::{App, Config};
use athenna_logger::Log;

/// What shows the error of a command, before the program ends with the exit code 1.
///
/// `Artisan::call()` gives the error back instead. Register a handler of your own with
/// [`ConsoleKernel::register_exception_handler()`].
///
/// # Examples
///
/// ```
/// use athenna_artisan::{ConsoleExceptionHandler, ExceptionHandler};
/// use athenna_common::prelude::*;
///
/// struct Handler;
///
/// impl ExceptionHandler for Handler {
///     async fn handle(&self, error: &Exception) {
///         // Report the error to a service, then show it as Athenna does.
///         ConsoleExceptionHandler.handle(error).await;
///     }
/// }
/// ```
pub trait ExceptionHandler: Send + Sync + 'static {
    /// Show or report the error.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::ExceptionHandler;
    /// use athenna_common::prelude::*;
    ///
    /// struct Quiet;
    ///
    /// impl ExceptionHandler for Quiet {
    ///     async fn handle(&self, _error: &Exception) {}
    /// }
    /// ```
    fn handle(&self, error: &Exception) -> impl Future<Output = ()> + Send;
}

/// The handler of Athenna for the errors of commands.
///
/// - With the code `E_SIMPLE_CLI`, only the message, as `[  error  ] The file exists.`, in
///   the channel `console`.
/// - With `app.prettify_exception` (`LOG_PRETTY`), the error with its help and the code
///   where it happened, in the channel `exception`.
/// - Otherwise, its name and its message, as `Exception: The file exists.`, in the channel
///   `exception`.
///
/// # Examples
///
/// ```
/// use athenna_artisan::{ConsoleExceptionHandler, ExceptionHandler};
/// use athenna_common::prelude::*;
///
/// async fn show(error: &Exception) {
///     ConsoleExceptionHandler.handle(error).await;
/// }
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct ConsoleExceptionHandler;

impl ExceptionHandler for ConsoleExceptionHandler {
    async fn handle(&self, error: &Exception) {
        if error.code == "E_SIMPLE_CLI" {
            Log::channel_or_vanilla("console").error(error.message.clone());
            return;
        }

        let log = Log::channel_or_vanilla("exception");

        if Config::get::<App>().prettify_exception {
            // One log for each line, so the formatter keeps the lines.
            for line in error.prettify().split('\n') {
                log.error(line);
            }

            return;
        }

        log.error(format!("{}: {}", error.name, error.message));
    }
}

/// The handler as the program keeps it.
trait RunHandler: Send + Sync {
    fn run<'a>(&'a self, error: &'a Exception) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
}

impl<H: ExceptionHandler> RunHandler for H {
    fn run<'a>(&'a self, error: &'a Exception) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(self.handle(error))
    }
}

static HANDLER: Mutex<Option<Arc<dyn RunHandler>>> = Mutex::new(None);

/// What the console of the application uses besides the commands.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::{ConsoleExceptionHandler, ConsoleKernel};
///
/// ConsoleKernel::register_exception_handler(ConsoleExceptionHandler);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct ConsoleKernel;

impl ConsoleKernel {
    /// Use this handler for the errors of the commands, instead of
    /// [`ConsoleExceptionHandler`]. The last one registered counts.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::{ConsoleKernel, ExceptionHandler};
    /// use athenna_common::prelude::*;
    ///
    /// struct Handler;
    ///
    /// impl ExceptionHandler for Handler {
    ///     async fn handle(&self, error: &Exception) {
    ///         eprintln!("It failed: {error}");
    ///     }
    /// }
    ///
    /// ConsoleKernel::register_exception_handler(Handler);
    /// ```
    pub fn register_exception_handler(handler: impl ExceptionHandler) {
        *HANDLER.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(handler));
    }
}

/// Show the error of a command with the handler of the project, or the one of Athenna.
pub(crate) async fn handle(error: &Exception) {
    let handler = HANDLER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();

    match handler {
        Some(handler) => handler.run(error).await,
        None => ConsoleExceptionHandler.handle(error).await,
    }
}
