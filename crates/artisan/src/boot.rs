//! What runs around a command: the providers of `load_app`, and the wait of `stay_alive`.
//!
//! The boot of `core` replaces the hooks with its own, which also loads `.env` and the
//! configuration. Without it, `load_app` runs the providers of the console.

use std::sync::{Mutex, OnceLock, PoisonError};

use athenna_common::Result;
use athenna_ioc::__private::{BoxedProvider, providers};
use athenna_ioc::Application;

use crate::spec::{Running, Spec};

/// What runs before and after a command.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Hooks {
    /// Before the command, with its settings.
    pub before: fn(&'static Spec) -> Running,
    /// After the command, and after the wait of `stay_alive`.
    pub after: fn(&'static Spec) -> Running,
}

static HOOKS: OnceLock<Hooks> = OnceLock::new();
/// How many commands with `load_app` are running, and the providers they started. A command
/// that another one calls finds the application running, so it neither starts it again nor
/// shuts it down.
static RUNNING: Mutex<(usize, Vec<BoxedProvider>)> = Mutex::new((0, Vec::new()));

/// Replace what runs before and after a command. Only the first call counts.
#[doc(hidden)]
pub fn set_hooks(hooks: Hooks) -> bool {
    HOOKS.set(hooks).is_ok()
}

pub(crate) fn hooks() -> Hooks {
    *HOOKS.get_or_init(|| Hooks { before, after })
}

fn before(spec: &'static Spec) -> Running {
    Box::pin(async move {
        if !spec.load_app {
            return Ok(());
        }

        let first = {
            let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);

            running.0 += 1;
            running.0 == 1
        };

        if !first {
            return Ok(());
        }

        let found = providers(Application::Console);

        for (_, provider) in &found {
            provider.register().await?;
        }

        for (_, provider) in &found {
            provider.boot().await?;
        }

        RUNNING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .1
            .extend(found.into_iter().map(|(_, provider)| provider));

        Ok(())
    })
}

fn after(spec: &'static Spec) -> Running {
    Box::pin(async move {
        if !spec.load_app {
            return Ok(());
        }

        let found = {
            let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);

            running.0 = running.0.saturating_sub(1);

            if running.0 > 0 {
                return Ok(());
            }

            std::mem::take(&mut running.1)
        };
        let mut first = None;

        for provider in &found {
            if let Err(error) = provider.shutdown().await {
                first.get_or_insert(error);
            }
        }

        first.map_or(Ok(()), Err)
    })
}

/// Wait for Ctrl+C or, on Unix, SIGTERM.
pub(crate) async fn wait_for_signal() -> Result<()> {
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
