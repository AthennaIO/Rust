//! Ctrl+C and SIGTERM.

use athenna_common::Result;
use athenna_logger::Log;

/// Wait for Ctrl+C or, on Unix, SIGTERM.
pub(crate) async fn wait() -> Result<()> {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;

        tokio::select! {
            result = tokio::signal::ctrl_c() => result?,
            _ = terminate.recv() => {}
        }
    }

    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await?;

    Ok(())
}

/// Once the shutdown began, a second Ctrl+C exits at once, with the code 130, without
/// waiting for the requests or the providers.
pub(crate) fn exit_on_second() {
    tokio::spawn(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            Log::channel_or_vanilla("application").warn("Stopped before the shutdown ended");
            Log::flush();
            std::process::exit(130);
        }
    });
}
