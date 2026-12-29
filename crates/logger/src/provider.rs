use athenna_common::Result;
use athenna_ioc::prelude::*;

use crate::Log;

/// Checks the configuration of the logs when the application starts, and installs the
/// subscriber of `tracing` with [`LogLayer`](crate::LogLayer), so the logs of `Log::` have
/// the fields of the spans, and the events of the other crates are written.
///
/// It stops the application when a channel cannot be built, as one with a driver or a
/// formatter that does not exist, or a `stack` with a channel that is not configured, and
/// when `LOG_LEVEL` is not a filter. When it stops, it waits for the logs of the files and
/// the webhooks.
///
/// The boot of the application runs it. A project never uses it.
///
/// # Examples
///
/// ```no_run
/// use athenna_ioc::prelude::*;
/// use athenna_logger::LoggerProvider;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// athenna_config::Config::set("logging.level", "warning").unwrap();
///
/// assert!(LoggerProvider.register().await.is_err());
/// # }
/// ```
#[provider]
#[derive(Debug, Clone, Copy)]
pub struct LoggerProvider;

impl Provider for LoggerProvider {
    async fn register(&self) -> Result<()> {
        crate::registry::check()?;

        Ok(())
    }

    async fn boot(&self) -> Result<()> {
        crate::layer::install();

        Ok(())
    }

    async fn shutdown(&self) -> Result<()> {
        Log::flush();

        Ok(())
    }
}
