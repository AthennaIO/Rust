//! Answers that go out in parts, as they are made: a text, server-sent events, a list in
//! JSON and a download.
//!
//! The parts wait in a channel of a few places, so a slow client makes the producer wait
//! and the memory never grows. The producer starts when the server sends the answer, in
//! a task of its own, and stops at its `.await` when the client goes away.

use std::fmt::{self, Debug, Formatter};
use std::future::{Future, IntoFuture, Ready, ready};
use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::pin::pin;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::task::Poll;
use std::time::Duration;

use athenna_common::{Exception, Result, Value};
use bytes::Bytes;
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream};
use futures_util::{FutureExt, Stream, StreamExt};
use http_body::Frame;
use http_body_util::BodyExt;
use serde::Serialize;
use tokio::sync::{mpsc, watch};
use tracing::Instrument;

use crate::context::Context;
use crate::response::{Body, HttpBody, Response};

/// The code of the error of `send()` once the client went away.
const CLIENT_GONE: &str = "E_CLIENT_GONE";

/// How many parts wait for a slow client before `send()` waits too.
const WAITING: usize = 16;

/// How long an event stream stays quiet before a comment keeps its connection open.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// True while the server closes, so the event streams end and the browsers reconnect to
/// the next server.
static CLOSING: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::channel(false).0);

/// Tell the event streams that the server closes, or that it listens again.
pub(crate) fn closing(value: bool) {
    CLOSING.send_replace(value);
}

/// Wait until the server closes.
pub(crate) async fn closed() {
    // The sender is a static, so the wait never fails.
    let _ = CLOSING.subscribe().wait_for(|closing| *closing).await;
}

/// Writes an error of a stream that already began: the handler of errors sees it, as any
/// error, and its answer is dropped.
pub(crate) type Reporter = Arc<dyn Fn(Exception) -> BoxFuture<'static, ()> + Send + Sync>;

/// What a stream needs when the server begins to send it.
pub(crate) struct Start {
    report: Reporter,
    origin: Arc<str>,
    span: tracing::Span,
}

impl Start {
    /// The request of the stream: its handler of errors, its host and its span.
    pub(crate) fn of(ctx: &Context) -> Self {
        let report = {
            let ctx = ctx.clone();

            Arc::new(move |error| crate::dispatch::report(ctx.clone(), error).boxed()) as Reporter
        };

        Self {
            report,
            origin: ctx.request.origin(),
            span: tracing::Span::current(),
        }
    }
}

/// A part of a stream, or the failure that cuts it.
enum Part<T> {
    Value(T),
    Failed,
}

/// The parts of a streamed answer, built when the server begins to send it.
pub(crate) struct Streaming(Box<Build>);

/// What builds the pieces of a stream, when the server begins to send it.
type Build = dyn FnOnce(&Start) -> BoxStream<'static, Chunk> + Send;

/// A piece of the body, or the error that cuts it.
type Chunk<T = Bytes> = std::io::Result<T>;

impl Streaming {
    /// Start the producer and give the body for the server.
    pub(crate) fn start(self, start: &Start) -> HttpBody {
        BodyExt::boxed(Pieces(Mutex::new((self.0)(start))))
    }
}

/// The body of a streamed answer. The server needs a body that it may share among
/// threads, and only one reads it, so its lock is never waited for.
struct Pieces(Mutex<BoxStream<'static, Chunk>>);

impl http_body::Body for Pieces {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> Poll<Option<Chunk<Frame<Bytes>>>> {
        let pieces = self
            .get_mut()
            .0
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);

        pieces
            .poll_next_unpin(context)
            .map(|piece| piece.map(|piece| piece.map(Frame::data)))
    }
}

/// The channel between the producer and the body, with the producer, which waits for
/// the server.
struct Channel<T> {
    receiver: mpsc::Receiver<Part<T>>,
    producer: Box<dyn FnOnce(Reporter) -> BoxFuture<'static, ()> + Send>,
}

impl<T: Send + 'static> Channel<T> {
    fn new<Fut>(produce: impl FnOnce(mpsc::Sender<Part<T>>) -> Fut) -> Self
    where
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        let (sender, receiver) = mpsc::channel(WAITING);
        let work = produce(sender.clone());

        Self {
            receiver,
            producer: Box::new(move |report| run(work, sender, report).boxed()),
        }
    }

    /// Start the producer inside the request, with its host and its span, and give the
    /// parts it sends.
    fn start(self, start: &Start) -> mpsc::Receiver<Part<T>> {
        let producer = (self.producer)(Arc::clone(&start.report));

        tokio::spawn(
            crate::request::Scope::Origin(start.origin.clone())
                .run(producer)
                .instrument(start.span.clone()),
        );

        self.receiver
    }
}

/// Run the producer until it ends, or until the client goes away. An error, or a panic,
/// cuts the answer, and the handler of errors writes it.
async fn run<T>(
    work: impl Future<Output = Result<()>>,
    sender: mpsc::Sender<Part<T>>,
    report: Reporter,
) {
    let outcome = tokio::select! {
        biased;
        () = sender.closed() => return,
        outcome = AssertUnwindSafe(work).catch_unwind() => outcome,
    };
    let error = match outcome {
        Ok(Ok(())) => return,
        Ok(Err(error)) if error.code == CLIENT_GONE => return,
        Ok(Err(error)) => error,
        Err(panic) => crate::dispatch::stopped(panic.as_ref()),
    };

    // The client sees the answer cut first, as the handler may take a while.
    let _ = sender.send(Part::Failed).await;

    report(error).await;
}

/// The error of `send()` once the client went away.
fn client_gone() -> Exception {
    Exception::new("The client is no longer receiving the answer.")
        .status(499)
        .code(CLIENT_GONE)
}

/// The error that cuts a body, so the client knows that it did not end.
fn cut() -> std::io::Error {
    std::io::Error::other("the answer stopped in the middle")
}

/// The pieces that a channel receives, and `close` after the last one, unless the
/// producer failed.
fn pieces(
    receiver: mpsc::Receiver<Part<Bytes>>,
    close: Option<Bytes>,
) -> BoxStream<'static, Chunk> {
    stream::unfold(Some((receiver, close)), |state| async move {
        let (mut receiver, close) = state?;

        loop {
            match receiver.recv().await {
                Some(Part::Value(bytes)) if bytes.is_empty() => {}
                Some(Part::Value(bytes)) => return Some((Ok(bytes), Some((receiver, close)))),
                Some(Part::Failed) => return Some((Err(cut()), None)),
                None => return close.map(|close| (Ok(close), None)),
            }
        }
    })
    .boxed()
}

/// A producer that sends each piece of a stream that may fail.
fn chunks<S, T, E>(chunks: S) -> Channel<Bytes>
where
    S: Stream<Item = std::result::Result<T, E>> + Send + 'static,
    T: Into<Bytes>,
    E: Into<Exception>,
{
    Channel::new(move |sender| async move {
        let sender = StreamSender(sender);
        let mut chunks = pin!(chunks);

        loop {
            let Some(chunk) = chunks.next().await else {
                break;
            };
            let chunk: Bytes = chunk.map_err(Into::into)?.into();

            sender.send(chunk).await?;
        }

        Ok(())
    })
}

/// Sends the pieces of a streamed answer, from the closure of
/// [`Response::stream()`](crate::Response::stream).
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn chat(ctx: Context) -> Result<Response> {
///     ctx.response
///         .stream(async |sender| {
///             sender.send("Hello, ").await?;
///             sender.send("Ana").await?;
///
///             Ok(())
///         })
///         .await
/// }
/// ```
#[derive(Debug, Clone)]
pub struct StreamSender(mpsc::Sender<Part<Bytes>>);

impl StreamSender {
    /// Send a piece of the answer: a text or bytes. When 16 pieces still wait for a slow
    /// client, it waits until one of them is sent.
    ///
    /// # Errors
    ///
    /// A 499 `E_CLIENT_GONE` once the client went away. Its `?` stops the closure, and
    /// the error is never written to the log.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn count(ctx: Context) -> Result<Response> {
    ///     ctx.response
    ///         .stream(async |sender| {
    ///             for number in 1..=3 {
    ///                 sender.send(format!("{number}\n")).await?;
    ///             }
    ///
    ///             Ok(())
    ///         })
    ///         .await
    /// }
    /// ```
    pub fn send(&self, chunk: impl Into<Bytes>) -> impl Future<Output = Result<()>> + Send + '_ {
        let part = Part::Value(chunk.into());

        async move { self.0.send(part).await.map_err(|_| client_gone()) }
    }

    /// Wait until the client goes away, for a closure that has nothing more to send but
    /// keeps the answer open. A closure that sends already stops when the client goes
    /// away, as its `send()` fails.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn watch(ctx: Context) -> Result<Response> {
    ///     ctx.response
    ///         .stream(async |sender| {
    ///             sender.send("watching").await?;
    ///             sender.closed().await; // until the client goes away
    ///
    ///             Ok(())
    ///         })
    ///         .await
    /// }
    /// ```
    pub async fn closed(&self) {
        self.0.closed().await;
    }
}

/// An answer that goes out in pieces, as they are made, from
/// [`Response::stream()`](crate::Response::stream) or
/// [`Response::stream_from()`](crate::Response::stream_from). `.await` answers.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn summary(ctx: Context) -> Result<Response> {
///     ctx.response
///         .stream(async |sender| {
///             sender.send("# Summary\n\n").await?;
///             sender.send("Every order was sent.").await?;
///
///             Ok(())
///         })
///         .content_type("text/markdown")
///         .await
/// }
/// ```
#[must_use = "a streamed answer does nothing until it is awaited"]
pub struct Streamed {
    response: Response,
    channel: Channel<Bytes>,
    content_type: Option<String>,
}

impl Streamed {
    /// Send this type of content, instead of `text/plain; charset=utf-8`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn page(ctx: Context) -> Result<Response> {
    ///     ctx.response
    ///         .stream(async |sender| sender.send("<p>Hello</p>").await)
    ///         .content_type("text/html; charset=utf-8")
    ///         .await
    /// }
    /// ```
    pub fn content_type(mut self, content_type: impl Into<String>) -> Self {
        self.content_type = Some(content_type.into());
        self
    }
}

impl Debug for Streamed {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Streamed")
            .field("content_type", &self.content_type)
            .finish_non_exhaustive()
    }
}

impl IntoFuture for Streamed {
    type Output = Result<Response>;
    type IntoFuture = Ready<Result<Response>>;

    fn into_future(self) -> Self::IntoFuture {
        let Self {
            response,
            channel,
            content_type,
        } = self;
        let streaming = Streaming(Box::new(move |start| pieces(channel.start(start), None)));

        ready(Ok(answer(
            &response,
            streaming,
            content_type.as_deref(),
            "text/plain; charset=utf-8",
        )))
    }
}

/// Answer with a stream, unless the answer was already given. A type of content that was
/// asked for wins over the one of the header, and `default` comes when there is none.
fn answer(
    response: &Response,
    streaming: Streaming,
    content_type: Option<&str>,
    default: &str,
) -> Response {
    if response.sent() {
        return response.clone();
    }

    if let Some(content_type) = content_type {
        response.header("Content-Type", content_type);
    }

    // A proxy as Nginx keeps the pieces until the end without it.
    response
        .header("X-Accel-Buffering", "no")
        .remove_header("Content-Length");
    response.answer(Body::Stream(streaming), Some(default), Value::Null)
}

/// One server-sent event: its data, and a name that the page listens for.
///
/// A text goes as it is, and any other value as JSON, as in `send()`. Data without a
/// name arrives at the `onmessage` of an `EventSource`, and one with a name at its
/// `addEventListener()`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_http::sse::Event;
///
/// async fn progress(ctx: Context) -> Result<Response> {
///     ctx.response
///         .event_stream(async |sender| {
///             sender.send(json!({ "percent": 50 })).await?; // `message`
///             sender.send(Event::new("done", json!({ "percent": 100 })).id("2")).await?;
///
///             Ok(())
///         })
///         .await
/// }
/// ```
#[derive(Clone)]
#[must_use = "an event does nothing until it is sent"]
pub struct Event {
    name: Option<String>,
    id: Option<String>,
    data: std::result::Result<String, String>,
    /// A comment, that keeps the connection open and that the browser skips.
    comment: bool,
}

impl Event {
    /// An event with a name, which the page listens for with
    /// `source.addEventListener(name, ...)`. A name with a line break goes to the handler
    /// of errors, and the event is skipped.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_http::sse::Event;
    ///
    /// let event = Event::new("order-shipped", json!({ "id": 7 }));
    /// ```
    pub fn new(name: impl Into<String>, data: impl Serialize) -> Self {
        Self {
            name: Some(name.into()),
            id: None,
            data: text(&data),
            comment: false,
        }
    }

    /// An event without a name, which browsers call `message`. Data sent alone is one
    /// too.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_http::sse::Event;
    ///
    /// let event = Event::message("Building");
    /// ```
    pub fn message(data: impl Serialize) -> Self {
        Self {
            name: None,
            id: None,
            data: text(&data),
            comment: false,
        }
    }

    /// Give the event an id. A browser that reconnects sends the last id it received in
    /// the header `Last-Event-ID`, so the stream may go on after it. An id with a line
    /// break goes to the handler of errors, and the event is skipped.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_http::sse::Event;
    ///
    /// async fn feed(ctx: Context) -> Result<Response> {
    ///     let after: u64 = ctx.request.header("Last-Event-ID").unwrap_or("0").parse()?;
    ///
    ///     ctx.response
    ///         .event_stream(async move |sender| {
    ///             for id in after + 1..=after + 3 {
    ///                 sender.send(Event::message(json!({ "id": id })).id(id.to_string())).await?;
    ///             }
    ///
    ///             Ok(())
    ///         })
    ///         .await
    /// }
    /// ```
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// The comment that keeps a quiet connection open.
    fn comment() -> Self {
        Self {
            name: None,
            id: None,
            data: Ok(String::new()),
            comment: true,
        }
    }

    /// The event as the browser reads it.
    fn encode(&self) -> Result<Bytes> {
        if self.comment {
            return Ok(Bytes::from_static(b": keep-alive\n\n"));
        }

        for (field, value) in [("name", &self.name), ("id", &self.id)] {
            if let Some(value) = value
                && value.contains(['\n', '\r', '\0'])
            {
                return Err(Exception::new(format!(
                    "The {field} of an event cannot have a line break: {value:?}."
                )));
            }
        }

        let data = self
            .data
            .as_ref()
            .map_err(|message| Exception::new(message.clone()))?;
        let mut text = String::with_capacity(data.len() + 16);

        if let Some(name) = &self.name {
            text.push_str("event: ");
            text.push_str(name);
            text.push('\n');
        }

        if let Some(id) = &self.id {
            text.push_str("id: ");
            text.push_str(id);
            text.push('\n');
        }

        // Each line of the data is a field of its own, so no line ends the event.
        let lines = match data.contains('\r') {
            true => data.replace("\r\n", "\n").replace('\r', "\n"),
            false => data.clone(),
        };

        for line in lines.split('\n') {
            text.push_str("data: ");
            text.push_str(line);
            text.push('\n');
        }

        text.push('\n');

        Ok(Bytes::from(text))
    }
}

/// The data of an event: a text as it is, and anything else as JSON.
fn text(data: &impl Serialize) -> std::result::Result<String, String> {
    match serde_json::to_value(data) {
        Ok(Value::String(text)) => Ok(text),
        Ok(other) => Ok(other.to_string()),
        Err(error) => Err(format!("The data of an event cannot be JSON: {error}.")),
    }
}

impl<T: Serialize> From<T> for Event {
    fn from(data: T) -> Self {
        Self::message(data)
    }
}

impl Debug for Event {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Event")
            .field("name", &self.name)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Sends the events of an event stream, from the closure of
/// [`Response::event_stream()`](crate::Response::event_stream).
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn deploy(ctx: Context) -> Result<Response> {
///     ctx.response
///         .event_stream(async |sender| {
///             for step in ["Building", "Migrating", "Done"] {
///                 sender.send(step).await?;
///             }
///
///             Ok(())
///         })
///         .await
/// }
/// ```
#[derive(Debug, Clone)]
pub struct EventSender(mpsc::Sender<Part<Event>>);

impl EventSender {
    /// Send an [`Event`](crate::sse::Event), or data for an event without a name. When 16 events still wait
    /// for a slow client, it waits until one of them is sent.
    ///
    /// # Errors
    ///
    /// A 499 `E_CLIENT_GONE` once the client went away. Its `?` stops the closure, and
    /// the error is never written to the log.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_http::sse::Event;
    ///
    /// async fn progress(ctx: Context) -> Result<Response> {
    ///     ctx.response
    ///         .event_stream(async |sender| {
    ///             sender.send(json!({ "percent": 50 })).await?;
    ///             sender.send(Event::new("done", json!({ "percent": 100 }))).await
    ///         })
    ///         .await
    /// }
    /// ```
    pub fn send(&self, event: impl Into<Event>) -> impl Future<Output = Result<()>> + Send + '_ {
        let part = Part::Value(event.into());

        async move { self.0.send(part).await.map_err(|_| client_gone()) }
    }

    /// Wait until the client goes away, for a closure that has nothing more to send but
    /// keeps the stream open. A closure that sends already stops when the client goes
    /// away, as its `send()` fails.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn watch(ctx: Context) -> Result<Response> {
    ///     ctx.response
    ///         .event_stream(async |sender| {
    ///             sender.send("watching").await?;
    ///             sender.closed().await; // until the client goes away
    ///
    ///             Ok(())
    ///         })
    ///         .await
    /// }
    /// ```
    pub async fn closed(&self) {
        self.0.closed().await;
    }
}

/// A stream of server-sent events, `text/event-stream`, from
/// [`Response::event_stream()`](crate::Response::event_stream) or
/// [`Response::event_stream_from()`](crate::Response::event_stream_from). `.await`
/// answers.
///
/// A quiet stream sends a comment every 15 seconds, so a proxy does not close its
/// connection. When the server begins to close, the stream ends without its end event,
/// so the browser reconnects to the next server.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_http::sse::Event;
///
/// async fn progress(ctx: Context) -> Result<Response> {
///     ctx.response
///         .event_stream(async |sender| {
///             sender.send(json!({ "percent": 50 })).await?;
///             sender.send(json!({ "percent": 100 })).await
///         })
///         .end_with(Event::new("done", json!({})))
///         .keep_alive(30.seconds())
///         .await
/// }
/// ```
#[must_use = "an event stream does nothing until it is awaited"]
pub struct EventStream {
    response: Response,
    channel: Channel<Event>,
    keep_alive: Duration,
    end: Option<Event>,
}

impl EventStream {
    /// Send a comment after this time without events, instead of 15 seconds.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn feed(ctx: Context) -> Result<Response> {
    ///     ctx.response
    ///         .event_stream(async |sender| sender.send("ready").await)
    ///         .keep_alive(30.seconds())
    ///         .await
    /// }
    /// ```
    pub fn keep_alive(mut self, every: Duration) -> Self {
        self.keep_alive = every;
        self
    }

    /// End the stream with this event, so the page knows that it ended and calls
    /// `source.close()`. Without it, the browser reconnects when the stream ends.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_http::sse::Event;
    ///
    /// async fn export(ctx: Context) -> Result<Response> {
    ///     ctx.response
    ///         .event_stream(async |sender| sender.send(json!({ "percent": 100 })).await)
    ///         .end_with(Event::new("done", json!({ "url": "/exports/7.csv" })))
    ///         .await
    /// }
    /// ```
    pub fn end_with(mut self, event: impl Into<Event>) -> Self {
        self.end = Some(event.into());
        self
    }
}

impl Debug for EventStream {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EventStream")
            .field("keep_alive", &self.keep_alive)
            .field("end", &self.end)
            .finish_non_exhaustive()
    }
}

impl IntoFuture for EventStream {
    type Output = Result<Response>;
    type IntoFuture = Ready<Result<Response>>;

    fn into_future(self) -> Self::IntoFuture {
        let Self {
            response,
            channel,
            keep_alive,
            end,
        } = self;
        let streaming = Streaming(Box::new(move |start| {
            events(Events {
                receiver: channel.start(start),
                keep_alive,
                end,
                closing: CLOSING.subscribe(),
                report: Arc::clone(&start.report),
            })
        }));

        if !response.sent() {
            response
                .header("Content-Type", "text/event-stream")
                .header("Cache-Control", "no-cache");
        }

        ready(Ok(answer(&response, streaming, None, "text/event-stream")))
    }
}

/// What the body of an event stream reads from.
struct Events {
    receiver: mpsc::Receiver<Part<Event>>,
    keep_alive: Duration,
    end: Option<Event>,
    closing: watch::Receiver<bool>,
    report: Reporter,
}

/// The events as the browser reads them, with a comment on a quiet stream, until the
/// producer ends, fails, or the server begins to close.
fn events(events: Events) -> BoxStream<'static, Chunk> {
    stream::unfold(Some(events), |state| async move {
        let mut state = state?;

        loop {
            let part = tokio::select! {
                biased;
                _ = state.closing.wait_for(|closing| *closing) => None,
                part = state.receiver.recv() => Some(part),
                () = tokio::time::sleep(state.keep_alive) => {
                    Some(Some(Part::Value(Event::comment())))
                }
            };
            // The server closes: the stream ends without its end event.
            let part = part?;

            let event = match part {
                Some(Part::Value(event)) => event,
                Some(Part::Failed) => return Some((Err(cut()), None)),
                None => {
                    let end = state.end.take()?;

                    match end.encode() {
                        Ok(bytes) => return Some((Ok(bytes), None)),
                        Err(error) => {
                            tokio::spawn((state.report)(error));

                            return None;
                        }
                    }
                }
            };

            match event.encode() {
                Ok(bytes) => return Some((Ok(bytes), Some(state))),
                Err(error) => {
                    tokio::spawn((state.report)(error));
                }
            }
        }
    })
    .boxed()
}

/// A list in JSON that goes out item by item, from
/// [`Response::json_stream()`](crate::Response::json_stream) or
/// [`Response::try_json_stream()`](crate::Response::try_json_stream). `.await` answers.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_common::stream::{self, StreamExt};
/// use athenna_http::prelude::*;
///
/// async fn index(ctx: Context) -> Result<Response> {
///     let orders = stream::iter(1..=3).map(|id| json!({ "id": id }));
///
///     ctx.response.json_stream(orders).key("orders").await // {"orders":[{"id":1},...]}
/// }
/// ```
#[must_use = "a JSON stream does nothing until it is awaited"]
pub struct JsonStream {
    response: Response,
    channel: Channel<Bytes>,
    key: Option<String>,
}

impl JsonStream {
    /// Put the list inside an object, under this key: `{"orders":[...]}`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_common::stream;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     ctx.response.json_stream(stream::iter(["Ana", "Lima"])).key("names").await
    /// }
    /// ```
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }
}

impl Debug for JsonStream {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("JsonStream")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl IntoFuture for JsonStream {
    type Output = Result<Response>;
    type IntoFuture = Ready<Result<Response>>;

    fn into_future(self) -> Self::IntoFuture {
        let Self {
            response,
            channel,
            key,
        } = self;
        let (open, close) = match key {
            Some(key) => (format!("{{{}:[", Value::String(key)), "]}"),
            None => ("[".to_string(), "]"),
        };
        let streaming = Streaming(Box::new(move |start| {
            stream::once(ready(Ok(Bytes::from(open))))
                .chain(pieces(
                    channel.start(start),
                    Some(Bytes::from_static(close.as_bytes())),
                ))
                .boxed()
        }));

        ready(Ok(answer(
            &response,
            streaming,
            None,
            "application/json; charset=utf-8",
        )))
    }
}

/// A download that is made while it goes out, from
/// [`Response::download_stream()`](crate::Response::download_stream) or
/// [`Response::try_download_stream()`](crate::Response::try_download_stream). The type of
/// content comes from the name. `.await` answers.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_common::stream;
/// use athenna_http::prelude::*;
///
/// async fn export(ctx: Context) -> Result<Response> {
///     let rows = stream::iter(["name,city\n", "Ana,Lima\n"]);
///
///     ctx.response.download_stream("users.csv", rows).await
/// }
/// ```
#[must_use = "a download does nothing until it is awaited"]
pub struct DownloadStream {
    response: Response,
    channel: Channel<Bytes>,
    name: String,
    content_type: Option<String>,
}

impl DownloadStream {
    /// Send this type of content, instead of the one of the name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_common::stream;
    /// use athenna_http::prelude::*;
    ///
    /// async fn export(ctx: Context) -> Result<Response> {
    ///     ctx.response
    ///         .download_stream("users.txt", stream::iter(["Ana\n", "Lima\n"]))
    ///         .content_type("text/csv")
    ///         .await
    /// }
    /// ```
    pub fn content_type(mut self, content_type: impl Into<String>) -> Self {
        self.content_type = Some(content_type.into());
        self
    }
}

impl Debug for DownloadStream {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DownloadStream")
            .field("name", &self.name)
            .field("content_type", &self.content_type)
            .finish_non_exhaustive()
    }
}

impl IntoFuture for DownloadStream {
    type Output = Result<Response>;
    type IntoFuture = Ready<Result<Response>>;

    fn into_future(self) -> Self::IntoFuture {
        let Self {
            response,
            channel,
            name,
            content_type,
        } = self;
        let streaming = Streaming(Box::new(move |start| pieces(channel.start(start), None)));
        let default = crate::response::content_type_of(&name);

        if !response.sent() {
            response.header("Content-Disposition", crate::response::disposition(&name));
        }

        ready(Ok(answer(
            &response,
            streaming,
            content_type.as_deref(),
            &default,
        )))
    }
}

impl Response {
    /// Answer in pieces, as a closure makes them, as the words of a model of AI. Each
    /// `sender.send()` reaches the client at once, and the type of content is
    /// `text/plain; charset=utf-8`, or the one of `.content_type()`. `.await` answers.
    ///
    /// The closure starts after the middlewares, when the server sends the answer, and
    /// never for a `HEAD`. It stops at its `.await` when the client goes away. An error
    /// or a panic inside it cuts the answer, and the handler of errors sees it, as any
    /// error, while its answer is dropped. `.timeout()` of the route does not cut it.
    ///
    /// The closure runs after the method returned, so it reads what it needs from
    /// `ctx.request` with `async move`, or before it, and a controller clones its
    /// services first. The session is saved before it starts, so it cannot change it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn chat(ctx: Context) -> Result<Response> {
    ///     ctx.response
    ///         .stream(async move |sender| {
    ///             let name: String = ctx.request.input("name")?.unwrap_or_default();
    ///
    ///             for word in ["Hello", ", ", &name] {
    ///                 sender.send(word.to_string()).await?;
    ///             }
    ///
    ///             Ok(())
    ///         })
    ///         .await
    /// }
    ///
    /// Route::post("/chat", chat);
    /// ```
    pub fn stream<F, Fut>(&self, produce: F) -> Streamed
    where
        F: FnOnce(StreamSender) -> Fut,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Streamed {
            response: self.clone(),
            channel: Channel::new(|sender| produce(StreamSender(sender))),
            content_type: None,
        }
    }

    /// Answer in pieces with a stream that already exists, of texts or bytes, as
    /// [`stream()`](Self::stream) does with a closure.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_common::stream;
    /// use athenna_http::prelude::*;
    ///
    /// async fn letters(ctx: Context) -> Result<Response> {
    ///     ctx.response.stream_from(stream::iter(["a", "b", "c"])).await
    /// }
    /// ```
    pub fn stream_from<S>(&self, chunks: S) -> Streamed
    where
        S: Stream + Send + 'static,
        S::Item: Into<Bytes>,
    {
        Streamed {
            response: self.clone(),
            channel: self::chunks(chunks.map(Ok::<_, Exception>)),
            content_type: None,
        }
    }

    /// Answer with server-sent events, `text/event-stream`, as a closure sends them, as
    /// the progress of a job. The page reads them with `new EventSource(url)`, which only
    /// sends a `GET`. `.await` answers.
    ///
    /// It works as [`stream()`](Self::stream): the closure starts when the server sends
    /// the answer and stops when the client goes away.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_http::sse::Event;
    ///
    /// async fn progress(ctx: Context) -> Result<Response> {
    ///     ctx.response
    ///         .event_stream(async |sender| {
    ///             for percent in [25, 50, 75, 100] {
    ///                 sender.send(json!({ "percent": percent })).await?;
    ///                 sleep(1.seconds()).await;
    ///             }
    ///
    ///             Ok(())
    ///         })
    ///         .end_with(Event::new("done", json!({})))
    ///         .await
    /// }
    ///
    /// Route::get("/exports/:id/progress", progress);
    /// ```
    pub fn event_stream<F, Fut>(&self, produce: F) -> EventStream
    where
        F: FnOnce(EventSender) -> Fut,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        EventStream {
            response: self.clone(),
            channel: Channel::new(|sender| produce(EventSender(sender))),
            keep_alive: KEEP_ALIVE,
            end: None,
        }
    }

    /// Answer with server-sent events from a stream that already exists, of [`Event`](crate::sse::Event)s
    /// or of data for events without a name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_common::stream::{self, StreamExt};
    /// use athenna_http::prelude::*;
    ///
    /// async fn ticks(ctx: Context) -> Result<Response> {
    ///     let events = stream::iter(1..=3).map(|tick| json!({ "tick": tick }));
    ///
    ///     ctx.response.event_stream_from(events).await
    /// }
    /// ```
    pub fn event_stream_from<S>(&self, events: S) -> EventStream
    where
        S: Stream + Send + 'static,
        S::Item: Into<Event>,
    {
        let channel = Channel::new(move |sender| async move {
            let sender = EventSender(sender);
            let mut events = pin!(events);

            loop {
                let Some(event) = events.next().await else {
                    break;
                };
                let event: Event = event.into();

                sender.send(event).await?;
            }

            Ok(())
        });

        EventStream {
            response: self.clone(),
            channel,
            keep_alive: KEEP_ALIVE,
            end: None,
        }
    }

    /// Answer with a list in JSON whose items go out one by one, as a stream gives them,
    /// so a long list never sits whole in memory. `.key("orders")` puts it in an object.
    /// `.await` answers.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_common::stream::{self, StreamExt};
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let orders = stream::iter(1..=1000).map(|id| json!({ "id": id }));
    ///
    ///     ctx.response.json_stream(orders).await // [{"id":1},{"id":2},...]
    /// }
    /// ```
    pub fn json_stream<S>(&self, items: S) -> JsonStream
    where
        S: Stream + Send + 'static,
        S::Item: Serialize,
    {
        self.try_json_stream(items.map(Ok::<_, Exception>))
    }

    /// Answer with a list in JSON from a stream whose items may fail, as the rows of a
    /// database. An error cuts the answer, so the client sees a JSON that did not end,
    /// and the handler of errors sees it, as any error.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_common::stream::{self, StreamExt};
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let orders = stream::iter(1..=3).map(|id| Ok::<_, Exception>(json!({ "id": id })));
    ///
    ///     ctx.response.try_json_stream(orders).key("orders").await
    /// }
    /// ```
    pub fn try_json_stream<S, T, E>(&self, items: S) -> JsonStream
    where
        S: Stream<Item = std::result::Result<T, E>> + Send + 'static,
        T: Serialize,
        E: Into<Exception>,
    {
        let channel = Channel::new(move |sender| async move {
            let sender = StreamSender(sender);
            let mut items = pin!(items);
            let mut first = true;

            loop {
                let Some(item) = items.next().await else {
                    break;
                };
                let chunk = {
                    let item = item.map_err(Into::into)?;
                    let mut chunk = Vec::with_capacity(128);

                    if !first {
                        chunk.push(b',');
                    }

                    serde_json::to_writer(&mut chunk, &item).map_err(|error| {
                        Exception::new(format!("An item of a JSON stream cannot be JSON: {error}."))
                    })?;
                    chunk
                };

                first = false;
                sender.send(chunk).await?;
            }

            Ok(())
        });

        JsonStream {
            response: self.clone(),
            channel,
            key: None,
        }
    }

    /// Answer with a download that is made while it goes out, as a report in CSV, so it
    /// never sits whole in memory. The type of content comes from the name. `.await`
    /// answers.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_common::stream::{self, StreamExt};
    /// use athenna_http::prelude::*;
    ///
    /// async fn export(ctx: Context) -> Result<Response> {
    ///     let rows = stream::iter(1..=1000).map(|id| format!("{id},Ana\n"));
    ///
    ///     ctx.response.download_stream("users.csv", rows).await
    /// }
    /// ```
    pub fn download_stream<S>(&self, name: impl Into<String>, chunks: S) -> DownloadStream
    where
        S: Stream + Send + 'static,
        S::Item: Into<Bytes>,
    {
        DownloadStream {
            response: self.clone(),
            channel: self::chunks(chunks.map(Ok::<_, Exception>)),
            name: name.into(),
            content_type: None,
        }
    }

    /// Answer with a download from a stream whose pieces may fail, as a file of a disk
    /// of `storage` or the answer of `HttpClient`. An error cuts the answer, so the
    /// browser marks the download as failed, and the handler of errors sees it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_common::stream::{self, StreamExt};
    /// use athenna_http::prelude::*;
    ///
    /// async fn export(ctx: Context) -> Result<Response> {
    ///     let rows = stream::iter(["name\n", "Ana\n"]).map(Ok::<_, Exception>);
    ///
    ///     ctx.response.try_download_stream("users.csv", rows).await
    /// }
    /// ```
    pub fn try_download_stream<S, T, E>(&self, name: impl Into<String>, chunks: S) -> DownloadStream
    where
        S: Stream<Item = std::result::Result<T, E>> + Send + 'static,
        T: Into<Bytes>,
        E: Into<Exception>,
    {
        DownloadStream {
            response: self.clone(),
            channel: self::chunks(chunks),
            name: name.into(),
            content_type: None,
        }
    }
}
