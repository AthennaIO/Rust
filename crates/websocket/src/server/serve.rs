//! Runs the method of a route with its socket, and closes the connection after it.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use athenna_common::{Exception, Result};
use athenna_config::Config;
use athenna_http::__private::upgrade::{Io, Upgraded, upgrade};
use athenna_http::{Context, Response, ServiceUnavailableException};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use super::config::WebSocketConfig;
use super::handler::SocketHandler;
use super::handshake;
use super::route::{Settings, Shared};
use crate::engine::{self, Options, SHORTEST_INTERVAL, WAITING};
use crate::{Socket, SocketSender, WebSocketError};

static OPEN: AtomicUsize = AtomicUsize::new(0);

/// A place among `websocket.max_connections`, given back when the connection ends.
struct Place;

impl Place {
    fn take(limit: Option<usize>) -> Option<Self> {
        let place = Self;
        let before = OPEN.fetch_add(1, Ordering::AcqRel);

        limit.is_none_or(|limit| before < limit).then_some(place)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        OPEN.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Answer 101, and run the method once the answer left.
pub(crate) fn open<M, H: SocketHandler<M>>(
    handler: Arc<H>,
    settings: &Shared,
    ctx: Context<H::Schema>,
) -> Result<Response> {
    let config = Config::get::<WebSocketConfig>();
    let settings = settings.read();
    let options = options(&settings, &config);
    let Some(place) = Place::take(config.max_connections) else {
        return Err(ServiceUnavailableException::new(
            "The server has no room for another WebSocket.",
        )
        .code("E_WEBSOCKET_TOO_MANY"));
    };
    let protocol = handshake::choose(&ctx, &settings.protocols);
    let given = ctx.clone();
    let chosen = protocol.clone();
    let talk = move |socket| handler.call(given, socket);
    let answer = upgrade(&ctx, async move |io, upgraded| {
        serve(io, upgraded, chosen, options, talk).await;
        drop(place);
    })
    .ok_or_else(handshake::not_supported)?;

    // Only once it is sure, so a refusal has no header of a 101.
    handshake::accept(&ctx, protocol.as_deref());

    Ok(answer)
}

fn options(settings: &Settings, config: &WebSocketConfig) -> Options {
    Options {
        max_message_size: settings.max_message_size.unwrap_or(config.max_message_size),
        ping_interval: settings
            .ping_interval
            .unwrap_or(config.ping_interval)
            .max(SHORTEST_INTERVAL),
        waiting: settings.waiting.unwrap_or(WAITING),
    }
}

async fn serve<F: Future<Output = Result<()>>>(
    io: Box<dyn Io>,
    upgraded: Upgraded,
    protocol: Option<String>,
    options: Options,
    talk: impl FnOnce(Socket) -> F,
) {
    let stream = WebSocketStream::from_raw_socket(io, Role::Server, Some(options.protocol())).await;
    let socket = engine::start(stream, protocol, options);
    // While this copy exists, the connection does not close when the method drops its own.
    let sender = socket.sender();
    let result = {
        let work = upgraded.run(talk(socket));

        tokio::pin!(work);
        tokio::select! {
            result = &mut work => result,
            () = leave(&upgraded, &sender) => work.await,
        }
    };

    finish(&upgraded, &sender, result).await;
}

/// Close the connection when the server closes, so the browser connects to the next one.
async fn leave(upgraded: &Upgraded, sender: &SocketSender) {
    upgraded.closing().await;
    sender.close(CloseCode::Away.into(), "").await;
}

/// Close the connection with what the method returned. The client never sees the error.
async fn finish(upgraded: &Upgraded, sender: &SocketSender, result: Result<()>) {
    match result {
        Ok(()) => sender.close(CloseCode::Normal.into(), "").await,
        // The client ended the connection, so there is nobody to tell and nothing to fix.
        Err(error) if sender.ending().is_some() && is_of_client(&error) => {}
        Err(error) => {
            tokio::join!(
                sender.close(CloseCode::Error.into(), ""),
                upgraded.report(error)
            );
        }
    }

    upgraded.log(sender.ended().await);
}

/// Tell if an error only says that the client went away or broke the protocol.
fn is_of_client(error: &Exception) -> bool {
    [
        WebSocketError::Closed { code: 0 },
        WebSocketError::Lost {
            reason: String::new(),
        },
        WebSocketError::MessageTooBig { limit: 0 },
        WebSocketError::InvalidMessage {
            reason: String::new(),
        },
    ]
    .into_iter()
    .any(|each| Exception::from(each).code == error.code)
}
