//! What answers a request that failed.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use athenna_common::{Exception, Result, Value, json};
use athenna_config::{App, Config};
use athenna_logger::Log;

use crate::config::HttpConfig;
use crate::context::ErrorContext;
use crate::exceptions::FOR_THE_CLIENT;
use crate::response::Response;

/// What answers a request that failed: the error of a method, of a route that does not
/// exist, or of a body that cannot be read.
///
/// [`HttpExceptionHandler`] is the one of Athenna. A project registers its own with
/// [`HttpKernel::register_exception_handler()`].
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_http::ExceptionHandler;
///
/// struct Handler;
///
/// impl ExceptionHandler for Handler {
///     async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
///         if ctx.error.code == "E_MAINTENANCE" {
///             return ctx.response.status(503).html("<h1>Back soon</h1>");
///         }
///
///         HttpExceptionHandler.handle(ctx).await
///     }
/// }
/// ```
pub trait ExceptionHandler: Send + Sync + 'static {
    /// Answer the request that failed, and write the error to the log.
    ///
    /// # Errors
    ///
    /// When the answer cannot be written. The request then answers a plain 500.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::ExceptionHandler;
    /// use athenna_http::prelude::*;
    ///
    /// struct Plain;
    ///
    /// impl ExceptionHandler for Plain {
    ///     async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
    ///         ctx.response.status(ctx.error.status).send(ctx.error.message.clone())
    ///     }
    /// }
    /// ```
    fn handle(&self, ctx: ErrorContext) -> impl Future<Output = Result<Response>> + Send;
}

/// The handler of errors of Athenna.
///
/// It answers with the JSON of the error and its status: `status`, `code`, `name`,
/// `message`, and `help` and `details` when they exist. Outside debug mode, `APP_DEBUG`,
/// an error with status 500 or more shows only a generic message, unless it is an error of
/// HTTP, as `ServiceUnavailableException::new("Back in a minute.")`, which is written for
/// the client. In debug mode, the answer has `other_infos`, the line of code and the causes
/// too.
///
/// Then it writes the error to the channel `exception` of the logger, unless its code is
/// in `http.logger.ignore_codes` or its status in `http.logger.ignore_statuses`. A panic,
/// `E_PANIC`, is not written again when `#[athenna::main]` of `athenna-core` already wrote
/// it, with the place in the code where it happened.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// Route::get("/orders/:id", async |_: Context| Err(NotFoundException::new("The order was not found.")));
///
/// let response = TestRequest::new().get("/orders/7").await;
///
/// response.assert_status_code(404).assert_body_contains(json!({
///     "code": "E_NOT_FOUND_ERROR",
///     "message": "The order was not found.",
/// }));
/// # }
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct HttpExceptionHandler;

impl HttpExceptionHandler {
    /// The codes of the errors that are not written to the log, from
    /// `http.logger.ignore_codes`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert!(HttpExceptionHandler::ignore_codes().is_empty());
    /// ```
    pub fn ignore_codes() -> Vec<String> {
        Config::get::<HttpConfig>().logger.ignore_codes.clone()
    }

    /// The statuses of the errors that are not written to the log, from
    /// `http.logger.ignore_statuses`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert!(HttpExceptionHandler::ignore_statuses().is_empty());
    /// ```
    pub fn ignore_statuses() -> Vec<u16> {
        Config::get::<HttpConfig>().logger.ignore_statuses.clone()
    }
}

impl ExceptionHandler for HttpExceptionHandler {
    async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
        if let Some(back) = crate::forms::back_with_errors(&ctx)? {
            return Ok(back);
        }

        let app = Config::get::<App>();
        let error = &ctx.error;
        let response = ctx
            .response
            .status(status_of(error))
            .send(body_of(error, app.debug))?;

        // A panic was already written by the hook of `#[athenna::main]`, with its place.
        if can_be_logged(error) && !crate::dispatch::already_logged(error) {
            let log = Log::channel_or_vanilla("exception");

            if app.prettify_exception {
                // One log for each line, so the formatter keeps the lines.
                for line in error.prettify().split('\n') {
                    log.error(line);
                }
            } else {
                log.error(error.to_log());
            }
        }

        Ok(response)
    }
}

/// The status of the answer: the one of the error, or 500 when it is not one of HTTP.
fn status_of(error: &Exception) -> u16 {
    match error.status {
        status @ 100..=599 => status,
        _ => 500,
    }
}

/// The JSON of an error, without what an error with status 500 or more hides outside
/// debug mode. An error of HTTP, as `ServiceUnavailableException`, was written for the
/// client, so it shows its message.
pub(crate) fn body_of(error: &Exception, debug: bool) -> Value {
    if debug {
        return error.to_log();
    }

    if status_of(error) >= 500 && !FOR_THE_CLIENT.contains(&error.name.as_str()) {
        return internal(status_of(error));
    }

    let mut body = error.to_json();

    if let Some(body) = body.as_object_mut() {
        body.remove("other_infos");
    }

    body
}

/// The answer of an error that shows nothing of it.
pub(crate) fn internal(status: u16) -> Value {
    json!({
        "status": status,
        "code": "E_INTERNAL_SERVER",
        "name": "InternalServerException",
        "message": "An internal server exception has occurred.",
    })
}

fn can_be_logged(error: &Exception) -> bool {
    let http = Config::get::<HttpConfig>();

    !http.logger.ignore_codes.contains(&error.code)
        && !http.logger.ignore_statuses.contains(&error.status)
}

trait RunHandler: Send + Sync {
    fn run(&self, ctx: ErrorContext)
    -> Pin<Box<dyn Future<Output = Result<Response>> + Send + '_>>;
}

impl<H: ExceptionHandler> RunHandler for H {
    fn run(
        &self,
        ctx: ErrorContext,
    ) -> Pin<Box<dyn Future<Output = Result<Response>> + Send + '_>> {
        Box::pin(self.handle(ctx))
    }
}

static HANDLER: Mutex<Option<Arc<dyn RunHandler>>> = Mutex::new(None);

/// What the HTTP server uses, besides the routes: the handler of errors.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_http::ExceptionHandler;
///
/// struct Handler;
///
/// impl ExceptionHandler for Handler {
///     async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
///         ctx.response.status(ctx.error.status).send(json!({ "error": ctx.error.code }))
///     }
/// }
///
/// HttpKernel::register_exception_handler(Handler);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct HttpKernel;

impl HttpKernel {
    /// Answer the requests that fail with this handler, instead of
    /// [`HttpExceptionHandler`].
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_http::ExceptionHandler;
    ///
    /// struct Handler;
    ///
    /// impl ExceptionHandler for Handler {
    ///     async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
    ///         HttpExceptionHandler.handle(ctx).await
    ///     }
    /// }
    ///
    /// HttpKernel::register_exception_handler(Handler);
    /// ```
    pub fn register_exception_handler(handler: impl ExceptionHandler) {
        *HANDLER.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(handler));
    }
}

/// Run the handler of the project, or the one of Athenna.
pub(crate) async fn handle(ctx: ErrorContext) -> Result<Response> {
    let handler = HANDLER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();

    match handler {
        Some(handler) => handler.run(ctx).await,
        None => HttpExceptionHandler.handle(ctx).await,
    }
}
