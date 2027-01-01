//! Opens the connection to a service: TCP, TLS and the request of the WebSocket.

use std::io;
use std::sync::{Arc, OnceLock};

use rustls::ClientConfig;
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::ServerName;
use rustls_platform_verifier::BuilderVerifierExt;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::client_async_with_config;
use tokio_tungstenite::tungstenite::Error;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use url::{Host, Url};

use crate::connect::safe_url;
use crate::engine::{self, Options};
use crate::{Socket, WebSocketError};

/// A connection with or without TLS.
trait Connection: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Connection for T {}

pub(crate) async fn open(
    url: &Url,
    request: Request,
    options: Options,
) -> Result<Socket, WebSocketError> {
    let connection = connect(url)
        .await
        .map_err(|error| failed(url, &error.to_string()))?;
    let (stream, response) =
        client_async_with_config(request, connection, Some(options.protocol()))
            .await
            .map_err(|error| refused(url, error))?;
    let protocol = response
        .headers()
        .get(http::header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);

    Ok(engine::start(stream, protocol, options))
}

async fn connect(url: &Url) -> io::Result<Box<dyn Connection>> {
    let is_secure = url.scheme() == "wss";
    let port = url.port().unwrap_or(if is_secure { 443 } else { 80 });
    // An IPv6 address has brackets in the URL, and none here.
    let host = match url.host() {
        Some(Host::Domain(name)) => name.to_string(),
        Some(Host::Ipv4(address)) => address.to_string(),
        Some(Host::Ipv6(address)) => address.to_string(),
        None => return Err(io::Error::other("the URL has no host")),
    };
    let stream = TcpStream::connect((host.as_str(), port)).await?;

    // A small message leaves at once, as a piece of audio.
    stream.set_nodelay(true)?;

    if !is_secure {
        return Ok(Box::new(stream));
    }

    let name = ServerName::try_from(host).map_err(io::Error::other)?;
    let stream = TlsConnector::from(tls()?).connect(name, stream).await?;

    Ok(Box::new(stream))
}

/// The same TLS of the HTTP client: the certificates that the system trusts.
fn tls() -> io::Result<Arc<ClientConfig>> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();

    if let Some(config) = CONFIG.get() {
        return Ok(Arc::clone(config));
    }

    let provider = Arc::new(aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(BuilderVerifierExt::with_platform_verifier)
        .map_err(io::Error::other)?
        .with_no_client_auth();

    Ok(Arc::clone(CONFIG.get_or_init(|| Arc::new(config))))
}

fn refused(url: &Url, error: Error) -> WebSocketError {
    match error {
        Error::Http(response) => WebSocketError::Refused {
            url: safe_url(url),
            status: response.status().as_u16(),
            body: response
                .body()
                .as_deref()
                .map(|body| String::from_utf8_lossy(body).into_owned())
                .unwrap_or_default()
                .into(),
        },
        error => failed(url, &error.to_string()),
    }
}

fn failed(url: &Url, reason: &str) -> WebSocketError {
    WebSocketError::Connection {
        url: safe_url(url),
        reason: reason.to_string(),
    }
}
