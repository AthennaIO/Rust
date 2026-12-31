//! The HTTP server on AWS Lambda: the events of API Gateway and of an Application Load
//! Balancer become requests, which the routes answer as they answer the server.

use std::net::{IpAddr, SocketAddr};

use athenna_common::{Exception, Result};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use lambda_http::request::RequestContext;
use lambda_http::{RequestExt, service_fn};

use crate::dispatch::{AFTER, Connection, dispatch};
use crate::router::Route;
use crate::server::Server;

impl Server {
    /// Answer the requests of AWS Lambda, from API Gateway (REST and HTTP APIs) and from an
    /// Application Load Balancer, until Lambda stops the function. Each event runs the
    /// routes, the middlewares and the handler of errors, as a request of the server.
    ///
    /// The answer is sent whole, so a stream of events never ends there: Lambda answers
    /// these events only once. The terminators and the log of a request run before the
    /// next event, because Lambda may freeze the function after the answer.
    ///
    /// `Ignite::new().http_server().aws_lambda()` of `core` calls it, after the boot.
    ///
    /// # Errors
    ///
    /// When the routes have a mistake, or with `E_AWS_LAMBDA` outside of Lambda, without
    /// the variables that Lambda gives, as `AWS_LAMBDA_RUNTIME_API`, or when its runtime
    /// stops.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<()> {
    /// Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
    ///
    /// Server::aws_lambda().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn aws_lambda() -> Result<()> {
        Route::register()?;
        // The runtime of Lambda panics without them: outside of Lambda, an error says so.
        inside_lambda()?;

        // The loop of the runtime of Lambda cannot move between threads, so it gets one of
        // its own, with a small runtime: Lambda sends one event at a time anyway.
        let (sender, receiver) = tokio::sync::oneshot::channel();

        std::thread::Builder::new()
            .name("aws-lambda".to_string())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(Exception::from)
                    .and_then(|runtime| {
                        runtime
                            .block_on(lambda_http::run(service_fn(answer)))
                            .map_err(|error| stopped(&error.to_string()))
                    });

                let _ = sender.send(result);
            })?;

        receiver
            .await
            .unwrap_or_else(|_| Err(stopped("its thread ended")))
    }
}

/// The variables that Lambda gives to the function, which its runtime needs.
fn inside_lambda() -> Result<()> {
    for name in [
        "AWS_LAMBDA_RUNTIME_API",
        "AWS_LAMBDA_FUNCTION_NAME",
        "AWS_LAMBDA_FUNCTION_MEMORY_SIZE",
        "AWS_LAMBDA_FUNCTION_VERSION",
    ] {
        if std::env::var(name).is_err() {
            return Err(stopped(&format!(
                "`{name}` is not set, so this is not AWS Lambda"
            )));
        }
    }

    if std::env::var("AWS_LAMBDA_FUNCTION_MEMORY_SIZE")
        .is_ok_and(|memory| memory.parse::<i32>().is_err())
    {
        return Err(stopped("`AWS_LAMBDA_FUNCTION_MEMORY_SIZE` is not a number"));
    }

    Ok(())
}

fn stopped(reason: &str) -> Exception {
    Exception::new(format!("The runtime of AWS Lambda stopped: {reason}."))
        .code("E_AWS_LAMBDA")
        .help("Run it inside AWS Lambda, or locally with `cargo lambda watch`.")
}

/// Answer one event.
async fn answer(
    request: lambda_http::Request,
) -> std::result::Result<http::Response<Full<Bytes>>, lambda_http::Error> {
    let connection = connection(&request);
    let response = dispatch(request, connection).await;
    let (parts, body) = response.into_parts();
    // A stream that fails after it began already went to the handler of errors. Lambda
    // sends nothing before the whole answer, so the client receives a 500.
    let response = match body.collect().await {
        Ok(collected) => http::Response::from_parts(parts, Full::new(collected.to_bytes())),
        Err(_) => {
            let mut response = http::Response::new(Full::new(Bytes::new()));

            *response.status_mut() = http::StatusCode::INTERNAL_SERVER_ERROR;
            response
        }
    };

    AFTER.close();
    AFTER.wait().await;
    AFTER.reopen();

    Ok(response)
}

/// Who called: API Gateway gives the address of the client and is always HTTPS. An
/// Application Load Balancer appends the address it saw to `X-Forwarded-For`, and writes
/// `X-Forwarded-Proto` itself.
fn connection(request: &lambda_http::Request) -> Connection {
    let headers = request.headers();
    let (remote, secure) = match request.request_context_ref() {
        Some(RequestContext::ApiGatewayV1(context)) => (
            context.identity.source_ip.as_deref().and_then(address),
            true,
        ),
        Some(RequestContext::ApiGatewayV2(context)) => {
            (context.http.source_ip.as_deref().and_then(address), true)
        }
        Some(RequestContext::Alb(_)) => {
            let remote = headers
                .get_all("x-forwarded-for")
                .iter()
                .filter_map(|value| value.to_str().ok())
                .flat_map(|value| value.split(','))
                .next_back()
                .and_then(address);
            let secure = headers
                .get("x-forwarded-proto")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|proto| proto.trim().eq_ignore_ascii_case("https"));

            (remote, secure)
        }
        _ => (None, false),
    };

    Connection {
        remote,
        local: None,
        secure,
    }
}

fn address(text: &str) -> Option<SocketAddr> {
    text.trim()
        .parse::<IpAddr>()
        .ok()
        .map(|ip| SocketAddr::new(ip, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_without_a_port_is_read() {
        assert_eq!(
            address(" 203.0.113.7 "),
            Some(SocketAddr::new([203, 0, 113, 7].into(), 0))
        );
        assert_eq!(address("unknown"), None);
    }
}
