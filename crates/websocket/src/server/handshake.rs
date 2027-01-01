//! The request that opens a WebSocket: what it must have, and which pages may send it.

use athenna_common::Result;
use athenna_config::Config;
use athenna_http::__private::upgrade::{header, host, matches};
use athenna_http::{
    BadRequestException, Context, ForbiddenException, HttpException, Middleware,
    NotImplementedException, RouteSchema,
};
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;

use super::config::WebSocketConfig;
use super::route::Shared;

/// The only version of the protocol.
const VERSION: &str = "13";

/// The size of a key, which is 16 bytes in base64.
const KEY_SIZE: usize = 24;

/// Checks the request before the middlewares of the route.
pub(crate) struct WebSocketHandshake(pub(crate) Shared);

impl Middleware for WebSocketHandshake {
    async fn handle(&self, ctx: Context) -> Result<()> {
        check_protocol(&ctx)?;
        check_origin(&ctx, self.0.read().origins.as_deref())
    }
}

/// The error of a connection that cannot leave HTTP.
pub(crate) fn not_supported() -> athenna_common::Exception {
    NotImplementedException::new("This connection cannot become a WebSocket.")
        .code("E_WEBSOCKET_NOT_SUPPORTED")
        .help("WebSockets need HTTP/1.1, and AWS Lambda does not have them.")
}

fn check_protocol(ctx: &Context) -> Result<()> {
    if ctx.request.version() == "2.0" {
        return Err(not_supported());
    }

    if !has(ctx, "connection", "upgrade") || !has(ctx, "upgrade", "websocket") {
        ctx.response.header("Upgrade", "websocket");

        return Err(HttpException::new("This route only answers WebSockets.")
            .status(426)
            .code("E_WEBSOCKET_EXPECTED"));
    }

    if header(ctx, "sec-websocket-version") != Some(VERSION) {
        ctx.response.header("Sec-WebSocket-Version", VERSION);

        return Err(malformed("its version is not 13"));
    }

    if header(ctx, "sec-websocket-key").is_none_or(|key| key.len() != KEY_SIZE) {
        return Err(malformed("it has no valid `Sec-WebSocket-Key`"));
    }

    Ok(())
}

fn malformed(problem: &str) -> athenna_common::Exception {
    BadRequestException::new(format!(
        "The request of the WebSocket is not valid: {problem}."
    ))
    .code("E_WEBSOCKET_HANDSHAKE")
}

/// Tell if a header with a list has a word, as `Connection: keep-alive, Upgrade`.
fn has(ctx: &Context, name: &str, word: &str) -> bool {
    header(ctx, name).is_some_and(|value| {
        value
            .split(',')
            .any(|each| each.trim().eq_ignore_ascii_case(word))
    })
}

/// Refuse the page of another site, which would use the cookies of who visits it. A program
/// sends no `Origin`, and has no cookies of a browser to use.
fn check_origin(ctx: &Context, own: Option<&[String]>) -> Result<()> {
    let Some(origin) = header(ctx, "origin") else {
        return Ok(());
    };
    let config = Config::get::<WebSocketConfig>();
    let allowed = own.unwrap_or(&config.origins);
    let origin = origin.to_ascii_lowercase();

    if is_same_host(&origin, host(ctx)) || allows(allowed, &origin) {
        return Ok(());
    }

    Err(
        ForbiddenException::new("This site may not open the WebSocket.")
            .code("E_WEBSOCKET_ORIGIN")
            .help("Add the origin of the page to `websocket.origins`, or to the `.origins()` of the route."),
    )
}

/// Only the host is compared: behind a proxy with TLS, the application may see `http` while
/// the page is `https`.
fn is_same_host(origin: &str, host: &str) -> bool {
    let page = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"));

    page.is_some_and(|page| without_port(page).eq_ignore_ascii_case(without_port(host)))
}

/// Take the usual port out, which a browser never writes and a proxy may.
fn without_port(host: &str) -> &str {
    host.strip_suffix(":443")
        .or_else(|| host.strip_suffix(":80"))
        .unwrap_or(host)
}

fn allows(allowed: &[String], origin: &str) -> bool {
    allowed
        .iter()
        .any(|pattern| matches(&pattern.to_ascii_lowercase(), origin))
}

/// The first protocol of the route that the client offered.
pub(crate) fn choose<S: RouteSchema>(ctx: &Context<S>, protocols: &[String]) -> Option<String> {
    let offered = header(ctx, "sec-websocket-protocol")?;

    protocols
        .iter()
        .find(|protocol| offered.split(',').any(|each| each.trim() == *protocol))
        .cloned()
}

/// Write the headers of the answer 101.
pub(crate) fn accept<S: RouteSchema>(ctx: &Context<S>, protocol: Option<&str>) {
    let key = header(ctx, "sec-websocket-key").unwrap_or_default();

    ctx.response
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Accept", derive_accept_key(key.as_bytes()));

    if let Some(protocol) = protocol {
        ctx.response.header("Sec-WebSocket-Protocol", protocol);
    }
}
