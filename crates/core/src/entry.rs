//! The `main` that `#[athenna::main]` writes.

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU8, Ordering};

use athenna_common::{Exception, Result};
use athenna_config::{App, Config};
use athenna_logger::Log;

use crate::boot::{self, Package};
use crate::{panic, providers};

/// What `main` may return: nothing, or a `Result`.
#[doc(hidden)]
pub trait Outcome {
    /// The result of `main`.
    fn into_result(self) -> Result<()>;
}

impl Outcome for () {
    fn into_result(self) -> Result<()> {
        Ok(())
    }
}

impl Outcome for Result<()> {
    fn into_result(self) -> Result<()> {
        self
    }
}

/// The code of a command that failed, which `artisan` already reported.
static EXIT_CODE: AtomicU8 = AtomicU8::new(1);

const E_COMMAND_EXIT: &str = "E_COMMAND_EXIT";

/// The error of a command that failed: its problem was already written, so `main` only
/// exits with its code.
pub(crate) fn exited(code: u8) -> Exception {
    EXIT_CODE.store(code, Ordering::Relaxed);

    Exception::new(format!("The command exited with the code {code}."))
        .code(E_COMMAND_EXIT)
        .help("Its error was already written.")
}

/// Prepare the process, run the application in a runtime with a thread for each core, and
/// give its exit code.
#[doc(hidden)]
pub fn main<A, F, O>(package: Package, application: A) -> ExitCode
where
    A: FnOnce() -> F,
    F: Future<Output = O>,
    O: Outcome,
{
    if let Err(error) = boot::prepare(Some(package), true) {
        return fatal(&error);
    }

    panic::install();

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return fatal(&error.into()),
    };
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
        runtime.block_on(async {
            let result = application().await.into_result();
            // The providers that `.fire()` started, or that an error left running.
            let stopped = providers::stop_all(false).await;

            result.and(stopped)
        })
    }));

    // The tasks that are still running end with the program.
    runtime.shutdown_background();

    let code = match result {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(error)) if error.code == E_COMMAND_EXIT => {
            ExitCode::from(EXIT_CODE.load(Ordering::Relaxed))
        }
        Ok(Err(error)) => return fatal(&error),
        // The hook of the panic already wrote it.
        Err(_) => ExitCode::FAILURE,
    };

    Log::flush();

    code
}

/// Write an error that stops the application, as `fatal`, and give the exit code 1.
fn fatal(error: &Exception) -> ExitCode {
    let log = Log::channel_or_vanilla("exception");

    if Config::get::<App>().prettify_exception {
        // One log for each line, so the formatter keeps the lines.
        for line in error.prettify().split('\n') {
            log.fatal(line);
        }
    } else {
        log.fatal(format!("{}: {}", error.name, error.message));
    }

    Log::flush();

    ExitCode::FAILURE
}
