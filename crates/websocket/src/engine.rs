//! The task that owns a connection. It reads and writes at the same time, so a slow side
//! never holds the other, and the pings are answered while the project is busy.

use std::time::Duration;

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, MissedTickBehavior, interval_at, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, Message as Frame, error::CapacityError};
use tracing::Instrument;

use crate::sender::Outgoing;
use crate::socket::Ending;
use crate::{Message, Socket, WebSocketError};

/// The messages that wait in each direction, in a connection of a route or of the client.
pub(crate) const WAITING: usize = 16;

/// How long the other side has to answer a close.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// How long the last frame has to leave.
const GOODBYE_WAIT: Duration = Duration::from_secs(1);

/// The smallest interval that the clock of tokio takes.
pub(crate) const SHORTEST_INTERVAL: Duration = Duration::from_millis(1);

/// The buffer of tungstenite is 128 KB for each connection, which is a lot for many of them.
const READ_BUFFER: usize = 16 * 1024;

/// The code of a close without a code, and the one of a lost connection, as in the browser.
const NO_CODE: u16 = 1005;
pub(crate) const LOST_CODE: u16 = 1006;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Options {
    pub(crate) max_message_size: usize,
    pub(crate) ping_interval: Duration,
    /// The messages that wait to leave. After them, the one that sends waits.
    pub(crate) waiting: usize,
}

impl Options {
    pub(crate) fn protocol(self) -> WebSocketConfig {
        let mut config = WebSocketConfig::default();

        config.read_buffer_size = READ_BUFFER;
        config.max_message_size = Some(self.max_message_size);
        config.max_frame_size = Some(self.max_message_size);
        config
    }
}

/// Why the reading stopped.
enum Ended {
    Closed(Ending),
    Failed {
        error: WebSocketError,
        /// What to tell the other side, when it may still listen.
        code: Option<CloseCode>,
    },
}

/// Start the task of an open connection and give its socket.
pub(crate) fn start<S>(
    stream: WebSocketStream<S>,
    protocol: Option<String>,
    options: Options,
) -> Socket
where
    S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    let (outgoing, to_send) = mpsc::channel(options.waiting);
    let (received, incoming) = mpsc::channel(WAITING);
    let (ending, ended) = watch::channel(None);

    tokio::spawn(run(stream, to_send, received, ending, options).in_current_span());

    Socket::new(outgoing, incoming, ended, protocol)
}

async fn run<S>(
    stream: WebSocketStream<S>,
    outgoing: mpsc::Receiver<Outgoing>,
    incoming: mpsc::Sender<Result<Message, WebSocketError>>,
    ending: watch::Sender<Option<Ending>>,
    options: Options,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut sink, mut source) = stream.split();
    let ended = {
        let reading = read(&mut source, &incoming, options);

        tokio::pin!(reading);
        tokio::select! {
            ended = &mut reading => ended,
            () = write(&mut sink, outgoing, options.ping_interval) => {
                timeout(CLOSE_WAIT, reading)
                    .await
                    .unwrap_or_else(|_| lost("the other side did not answer the close"))
            }
        }
    };

    // The last frame, which nobody has to receive.
    let _ = timeout(GOODBYE_WAIT, goodbye(&mut sink, &ended)).await;
    drop((sink, source));

    // The ending comes first, so who sees the end of the messages already has its code.
    match ended {
        Ended::Closed(end) => {
            ending.send_replace(Some(end));
        }
        Ended::Failed { error, .. } => {
            ending.send_replace(Some(Ending::lost()));
            // The project may have dropped the socket, and then nobody needs the error.
            let _ = incoming.send(Err(error)).await;
        }
    }
}

/// Give the messages to the socket until the connection ends.
async fn read<S>(
    source: &mut SplitStream<WebSocketStream<S>>,
    incoming: &mpsc::Sender<Result<Message, WebSocketError>>,
    options: Options,
) -> Ended
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    // Each ping has an answer, so two of them without a sign mean a dead connection.
    let silence = options.ping_interval * 2;

    loop {
        // Without who reads, the messages are dropped, and the close is still seen.
        let room = incoming.reserve().await.ok();
        let frame = match timeout(silence, source.next()).await {
            Err(_) => return lost("the other side stopped answering the pings"),
            Ok(None) => return lost("the connection ended without a close"),
            Ok(Some(Err(error))) => return failed(&error, options.max_message_size),
            Ok(Some(Ok(frame))) => frame,
        };

        if let Frame::Close(frame) = frame {
            return Ended::Closed(closed(frame));
        }

        if let (Some(room), Some(message)) = (room, Message::from_frame(frame)) {
            room.send(Ok(message));
        }
    }
}

/// Send the messages and the pings until a close, or until the connection fails.
async fn write<S>(
    sink: &mut SplitSink<WebSocketStream<S>, Frame>,
    mut outgoing: mpsc::Receiver<Outgoing>,
    every: Duration,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut pings = interval_at(Instant::now() + every, every);

    pings.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        let frame = tokio::select! {
            next = outgoing.recv() => match next {
                Some(Outgoing::Message(message)) => message.into_frame(),
                Some(Outgoing::Close(code, reason)) => close(code.into(), reason),
                // The project dropped the socket and every sender.
                None => close(CloseCode::Normal, String::new()),
            },
            _ = pings.tick() => Frame::Ping(bytes::Bytes::new()),
        };
        let is_last = frame.is_close();

        if sink.send(frame).await.is_err() || is_last {
            return;
        }
    }
}

/// Answer the close of the other side, or tell it why the connection ends.
async fn goodbye<S>(sink: &mut SplitSink<WebSocketStream<S>, Frame>, ended: &Ended)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    // The other side may be gone already, and nobody waits for this frame.
    let _ = match ended {
        Ended::Failed { code: None, .. } => return,
        Ended::Failed {
            code: Some(code), ..
        } => sink.send(close(*code, String::new())).await,
        Ended::Closed(_) => sink.flush().await,
    };
}

fn close(code: CloseCode, reason: String) -> Frame {
    Frame::Close(Some(CloseFrame {
        code,
        reason: reason.into(),
    }))
}

fn closed(frame: Option<CloseFrame>) -> Ending {
    frame.map_or_else(
        || Ending::new(NO_CODE, String::new()),
        |frame| Ending::new(frame.code.into(), frame.reason.to_string()),
    )
}

fn lost(reason: &str) -> Ended {
    Ended::Failed {
        error: WebSocketError::Lost {
            reason: reason.to_string(),
        },
        code: None,
    }
}

fn failed(error: &Error, limit: usize) -> Ended {
    let (error, code) = match error {
        Error::Capacity(CapacityError::MessageTooLong { .. }) => (
            WebSocketError::MessageTooBig { limit },
            Some(CloseCode::Size),
        ),
        Error::Utf8(_) => (
            WebSocketError::InvalidMessage {
                reason: "a text is not UTF-8".to_string(),
            },
            Some(CloseCode::Invalid),
        ),
        Error::Protocol(problem) => (
            WebSocketError::Lost {
                reason: problem.to_string(),
            },
            Some(CloseCode::Protocol),
        ),
        error => (
            WebSocketError::Lost {
                reason: error.to_string(),
            },
            None,
        ),
    };

    Ended::Failed { error, code }
}
