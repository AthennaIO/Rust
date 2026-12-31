//! The providers of the running applications: started once, shut down when the last
//! application that needs them stops.

use athenna_common::{Exception, Result};
use athenna_ioc::__private::{BoxedProvider, PROVIDERS};
use athenna_ioc::Application;
use athenna_logger::Log;
use tokio::sync::Mutex;

struct Started {
    name: &'static str,
    provider: BoxedProvider,
}

struct State {
    /// How many applications, commands or tests use the providers.
    leases: usize,
    /// The providers, in the order they started.
    started: Vec<Started>,
}

/// An async lock: an application that starts while another one boots waits for the boot to
/// end, instead of using providers that are half ready.
static STATE: Mutex<State> = Mutex::const_new(State {
    leases: 0,
    started: Vec::new(),
});

/// Run `register()` and then `boot()` of the providers of the applications that are not
/// running yet, one at a time, in order: the ones of Athenna first, then the ones of the
/// project, each group by name. With no application, every provider.
///
/// Each call is a lease, which [`stop()`] gives back, unless it fails: then the providers
/// that this call booted are shut down.
pub(crate) async fn start(applications: &[Application], logs: bool) -> Result<()> {
    let mut state = STATE.lock().await;
    let mut found: Vec<(&'static str, BoxedProvider)> = PROVIDERS
        .iter()
        .filter(|registration| {
            !state
                .started
                .iter()
                .any(|started| started.name == registration.name)
        })
        .map(|registration| (registration.name, (registration.create)()))
        .filter(|(_, provider)| {
            applications.is_empty()
                || provider
                    .applications()
                    .iter()
                    .any(|application| applications.contains(application))
        })
        .collect();

    found.sort_by_key(|(name, _)| (!is_athenna(name), *name));

    for (name, provider) in &found {
        provider
            .register()
            .await
            .map_err(|error| failed(error, name, "register"))?;
    }

    let mut booted = Vec::with_capacity(found.len());
    let mut error = None;

    for (name, provider) in found {
        if let Err(failure) = provider.boot().await {
            error = Some(failed(failure, name, "boot"));
            break;
        }

        booted.push(Started { name, provider });
    }

    if let Some(error) = error {
        // What started in this call stops again, so a test that fails to boot leaves
        // nothing open. The error of the boot is the one to show.
        let _ = shut_down(booted, false).await;

        return Err(error);
    }

    if logs {
        let log = Log::channel_or_vanilla("application");

        for started in &booted {
            log.success(format!(
                "Provider ({{yellow}} {}) successfully booted",
                short(started.name)
            ));
        }
    }

    state.leases += 1;
    state.started.extend(booted);

    Ok(())
}

/// Give back a lease of [`start()`]. The last one runs `shutdown()` of every provider, in
/// the reverse order of the boot. An error of one provider does not stop the others: the
/// first one is returned, and the next ones are written to the channel `exception`.
pub(crate) async fn stop(logs: bool) -> Result<()> {
    let started = {
        let mut state = STATE.lock().await;

        state.leases = state.leases.saturating_sub(1);

        if state.leases > 0 {
            return Ok(());
        }

        std::mem::take(&mut state.started)
    };

    shut_down(started, logs).await
}

/// Shut down every provider that is still running, whatever the leases: the end of `main`.
pub(crate) async fn stop_all(logs: bool) -> Result<()> {
    let started = {
        let mut state = STATE.lock().await;

        state.leases = 0;
        std::mem::take(&mut state.started)
    };

    shut_down(started, logs).await
}

async fn shut_down(started: Vec<Started>, logs: bool) -> Result<()> {
    let mut first = None;

    for started in started.into_iter().rev() {
        match started.provider.shutdown().await {
            Ok(()) if logs => Log::channel_or_vanilla("application").success(format!(
                "Provider ({{yellow}} {}) successfully shutdown",
                short(started.name)
            )),
            Ok(()) => {}
            Err(error) => {
                let error = failed(error, started.name, "shutdown");

                match first {
                    None => first = Some(error),
                    Some(_) => Log::channel_or_vanilla("exception")
                        .error(format!("{}: {}", error.name, error.message)),
                }
            }
        }
    }

    first.map_or(Ok(()), Err)
}

/// The error of a provider, with the provider and the method in its message.
fn failed(mut error: Exception, name: &str, method: &str) -> Exception {
    error.message = format!("{}::{method}() failed: {}", short(name), error.message);
    error
}

/// A provider of a crate of Athenna, as `athenna_http::provider::HttpProvider`.
fn is_athenna(name: &str) -> bool {
    name.starts_with("athenna_")
}

/// The name of the struct, without its module.
fn short(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_provider_is_its_struct() {
        assert_eq!(
            short("athenna_http::provider::HttpProvider"),
            "HttpProvider"
        );
        assert_eq!(short("AppProvider"), "AppProvider");
    }

    #[test]
    fn the_providers_of_athenna_come_first() {
        let mut names = vec!["api::AppProvider", "athenna_http::HttpProvider", "zoo::Z"];

        names.sort_by_key(|name| (!is_athenna(name), *name));

        assert_eq!(
            names,
            ["athenna_http::HttpProvider", "api::AppProvider", "zoo::Z"]
        );
    }
}
