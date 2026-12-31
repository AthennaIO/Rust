//! The HTTP server as an application, and the command `serve`.

use std::net::IpAddr;

use athenna_artisan::{Command, command};
use athenna_common::Result;
use athenna_http::Server;
use athenna_ioc::Application;
use athenna_logger::Log;

use crate::ignite::{self, Ignite};

/// The options of [`Ignite::http_server()`].
#[derive(Debug, Clone, Default)]
pub(crate) struct HttpOptions {
    host: Option<String>,
    port: Option<u16>,
    #[cfg(feature = "aws-lambda")]
    pub(crate) aws_lambda: bool,
}

impl Ignite {
    /// Start the HTTP server, on `http.host` and `http.port`, with the providers of
    /// `Application::Http`. `.await` runs it until Ctrl+C or SIGTERM: then it stops
    /// accepting connections, waits for the requests up to `http.shutdown_timeout`, and
    /// runs `shutdown()` of the providers, in the reverse order. A second Ctrl+C exits at
    /// once.
    ///
    /// It may run with the other applications in the same process, which share the
    /// providers.
    ///
    /// # Errors
    ///
    /// When `.env`, the configuration or a provider fails, or when the server cannot
    /// listen.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::prelude::*;
    /// use athenna_core::prelude::*;
    ///
    /// #[athenna_core::main]
    /// async fn main() -> Result<()> {
    ///     Ignite::new().http_server().await
    /// }
    /// ```
    pub fn http_server(self) -> Self {
        self.add(Application::Http)
    }

    /// The host of the HTTP server, instead of `http.host`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_core::prelude::*;
    ///
    /// let ignite = Ignite::new().http_server().host("127.0.0.1");
    /// ```
    pub fn host(mut self, host: impl Into<String>) -> Self {
        self.http_mut().host = Some(host.into());
        self
    }

    /// The port of the HTTP server, instead of `http.port`. `0` takes a free port.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_core::prelude::*;
    ///
    /// let ignite = Ignite::new().http_server().port(4000);
    /// ```
    pub fn port(mut self, port: u16) -> Self {
        self.http_mut().port = Some(port);
        self
    }
}

/// Listen, and write where.
pub(crate) async fn listen(options: &HttpOptions, logs: bool) -> Result<()> {
    let mut listen = Server::listen();

    if let Some(host) = &options.host {
        listen = listen.host(host.clone());
    }

    if let Some(port) = options.port {
        listen = listen.port(port);
    }

    let address = listen.await?;

    if logs {
        let host = Server::get_host().unwrap_or_else(|| address.ip().to_string());

        Log::channel_or_vanilla("application").success(format!(
            "Http server started on ({{yellow}} {})",
            shown(&host, address.port())
        ));
    }

    Ok(())
}

/// Where the server listens, as a browser writes it: `::1` is `localhost`.
fn shown(host: &str, port: u16) -> String {
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V6(ip)) if ip.is_loopback() => format!("localhost:{port}"),
        Ok(IpAddr::V6(ip)) => format!("[{ip}]:{port}"),
        _ => format!("{host}:{port}"),
    }
}

#[cfg(feature = "aws-lambda")]
impl Ignite {
    /// Run the HTTP server on AWS Lambda, as an Application Load Balancer or API Gateway
    /// calls it, instead of listening on a port. Write it in a program of its own, as
    /// `src/bin/lambda.rs`, and build it with `cargo lambda build --release`.
    ///
    /// The boot is the same as the one of the server. Lambda stops the function by itself,
    /// so there is no shutdown. Logs go to the standard output, which CloudWatch reads.
    ///
    /// # Errors
    ///
    /// When the boot fails, or with `E_AWS_LAMBDA` outside of Lambda.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::prelude::*;
    /// use athenna_core::prelude::*;
    ///
    /// #[athenna_core::main]
    /// async fn main() -> Result<()> {
    ///     Ignite::new().http_server().aws_lambda().await
    /// }
    /// ```
    pub fn aws_lambda(mut self) -> Self {
        self.http_mut().aws_lambda = true;
        self
    }
}

/// The HTTP server on AWS Lambda, alone in its process.
#[cfg(feature = "aws-lambda")]
pub(crate) async fn lambda(ignite: Ignite) -> Result<()> {
    if ignite.applications() != [Application::Http] {
        return Err(athenna_common::Exception::new(
            "AWS Lambda runs only the HTTP server, alone in its process.",
        )
        .code("E_AWS_LAMBDA")
        .help("Write a program for each application, as `src/bin/lambda.rs`."));
    }

    let options = ignite.options().clone();
    let applications = ignite.applications().to_vec();

    crate::ignite::start(&options, &applications).await?;

    let result = Server::aws_lambda().await;
    let stopped = crate::providers::stop(false).await;

    result.and(stopped)
}

/// Serve your application, until Ctrl+C or SIGTERM.
///
/// It starts the HTTP server on `http.host` and `http.port`, runs the providers of
/// `Application::Http`, with the options of the `Ignite` of the program, and stops
/// gracefully: the requests that are running end, up to
/// `http.shutdown_timeout`, and then the providers shut down.
///
/// # Examples
///
/// ```shell
/// cargo run -- serve
/// PORT=4000 cargo run -- serve
/// ```
#[command("serve")]
pub struct ServeCommand {}

impl Command for ServeCommand {
    async fn handle(&mut self) -> Result<()> {
        Ignite::with(ignite::remembered(), vec![Application::Http]).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_shown_as_a_browser_writes_it() {
        assert_eq!(shown("::1", 3000), "localhost:3000");
        assert_eq!(shown("::", 3000), "[::]:3000");
        assert_eq!(shown("0.0.0.0", 3000), "0.0.0.0:3000");
        assert_eq!(shown("localhost", 3000), "localhost:3000");
    }
}
