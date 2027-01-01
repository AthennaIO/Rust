//! How the body of a request is read: a stream of its bytes, within its limit and its
//! deadline.

use std::error::Error;
use std::fmt;
use std::future::poll_fn;
use std::io;
use std::ops::DerefMut;
use std::pin::{Pin, pin};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::task::Poll;
use std::time::Duration;

use athenna_common::{Exception, Result, Value};
use bytes::{Bytes, BytesMut};
use futures_util::{FutureExt, Stream, StreamExt, stream};
use http::HeaderMap;
use http::header::CONTENT_LENGTH;
use http_body_util::BodyExt;
use tokio::io::{AsyncRead, ReadBuf};
use tokio::time::Instant;

use crate::exceptions::{
    BadRequestException, InternalServerException, PayloadTooLargeException, RequestTimeoutException,
};

/// How much of a body must arrive in each `http.body_timeout`, on average.
const SLOW_BODY_BYTES: usize = 16 * 1024;

/// Why a body stopped: the exception of the answer, inside an error of the stream.
#[derive(Debug)]
pub(crate) struct Stopped(pub(crate) Exception);

impl fmt::Display for Stopped {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

impl Error for Stopped {}

/// The bytes of a body, as they arrive.
pub(crate) type Frames = Pin<Box<dyn Stream<Item = std::result::Result<Bytes, Stopped>> + Send>>;

/// What the stream of a body keeps between two frames.
struct Reading<P> {
    body: Pin<P>,
    read: usize,
    started: Instant,
    limit: usize,
    body_timeout: Option<Duration>,
    done: bool,
}

/// The bytes of a body, as they arrive, up to the limit: a bigger one fails with a 413.
/// A body that arrives slower than 16 KB in each `body_timeout`, on average, fails with
/// a 408. After an error, the stream ends.
///
/// # Errors
///
/// Fails with a 413 when the `Content-Length` is over the limit.
pub(crate) fn frames<B>(
    body: B,
    headers: &HeaderMap,
    limit: usize,
    body_timeout: Option<Duration>,
) -> Result<Frames>
where
    B: http_body::Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    let reading = reading(Box::pin(body), headers, limit, body_timeout)?;

    Ok(Box::pin(stream::unfold(reading, async |mut reading| {
        let data = next(&mut reading).await?;

        Some((data, reading))
    })))
}

/// Start to read a body, unless it already says that it is too big.
fn reading<P>(
    body: Pin<P>,
    headers: &HeaderMap,
    limit: usize,
    body_timeout: Option<Duration>,
) -> Result<Reading<P>> {
    let length = headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok());

    if length.is_some_and(|length| length > limit) {
        return Err(too_large(limit));
    }

    Ok(Reading {
        body,
        read: 0,
        started: Instant::now(),
        limit,
        body_timeout,
        done: false,
    })
}

/// The next bytes of a body.
async fn next<P>(reading: &mut Reading<P>) -> Option<std::result::Result<Bytes, Stopped>>
where
    P: DerefMut<Target: http_body::Body<Data = Bytes>>,
{
    if reading.done {
        return None;
    }

    loop {
        let frame = match reading.body_timeout {
            None => {
                let frame = reading.body.as_mut().frame().await;
                frame.map(|frame| frame.map_err(drop))
            }
            Some(each) => {
                // One `body_timeout` for the first 16 KB, and one more for each 16 KB after.
                let allowed = u32::try_from(reading.read / SLOW_BODY_BYTES + 1).unwrap_or(u32::MAX);
                let deadline = reading.started + each.saturating_mul(allowed);

                let mut body = reading.body.as_mut();
                // The error is not shown, and may not go to another thread.
                let mut frame = body
                    .frame()
                    .map(|frame| frame.map(|frame| frame.map_err(drop)));
                // What already arrived needs no timer.
                let arrived = poll_fn(|context| Poll::Ready(frame.poll_unpin(context))).await;
                let waited = match arrived {
                    Poll::Ready(frame) => Ok(frame),
                    Poll::Pending => tokio::time::timeout_at(deadline, frame).await,
                };

                match waited {
                    Ok(frame) => frame,
                    Err(_) => {
                        let error = RequestTimeoutException::new("The body arrived too slowly.");

                        return Some(stop(reading, error));
                    }
                }
            }
        };

        let frame = match frame? {
            Ok(frame) => frame,
            Err(_) => {
                let error = BadRequestException::new("The body could not be read.");

                return Some(stop(reading, error));
            }
        };

        // Trailers are not part of the body.
        if let Ok(data) = frame.into_data() {
            if reading.read + data.len() > reading.limit {
                let error = too_large(reading.limit);

                return Some(stop(reading, error));
            }

            reading.read += data.len();

            return Some(Ok(data));
        }
    }
}

/// End the stream with an error.
fn stop<P>(reading: &mut Reading<P>, error: Exception) -> std::result::Result<Bytes, Stopped> {
    reading.done = true;

    Err(Stopped(error))
}

fn too_large(limit: usize) -> Exception {
    PayloadTooLargeException::new(format!("The body is bigger than {limit} bytes."))
}

/// Read the whole body into memory, up to the limit, as [`frames`] does.
///
/// # Errors
///
/// Fails with a 413 when the body is over the limit, a 408 when it arrives too slowly,
/// and a 400 when it cannot be read.
pub(crate) async fn read<B>(
    body: B,
    headers: &HeaderMap,
    limit: usize,
    body_timeout: Option<Duration>,
) -> Result<Bytes>
where
    B: http_body::Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    // Most requests have no body, as a `GET`.
    if body.is_end_stream() {
        return Ok(Bytes::new());
    }

    let body = pin!(body);
    let mut reading = reading(body, headers, limit, body_timeout)?;
    let Some(first) = next(&mut reading).await else {
        return Ok(Bytes::new());
    };
    let first = first.map_err(|stopped| stopped.0)?;
    let Some(second) = next(&mut reading).await else {
        // A small body comes at once, so there is nothing to join.
        return Ok(first);
    };
    let mut read = BytesMut::from(first);

    read.extend_from_slice(&second.map_err(|stopped| stopped.0)?);

    while let Some(data) = next(&mut reading).await {
        read.extend_from_slice(&data.map_err(|stopped| stopped.0)?);
    }

    Ok(read.freeze())
}

/// The most levels of brackets in the name of a field, as PHP: a deeper name is left
/// out.
const MAX_DEPTH: usize = 64;

/// A part of the name of a field: `address[city]` is `address` and `city`, and `[]` adds
/// to a list.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    Key(String),
    Push,
}

/// The parts of the name of a field, as PHP reads them: `items[0][sku]` is `items`, `0`
/// and `sku`. A name without a text before `[`, or whose first `[` never closes, is a
/// key as it is; what follows the last `]` is ignored. `None` for a name deeper than
/// `MAX_DEPTH`.
fn segments(name: &str) -> Option<Vec<Segment>> {
    let whole = || Some(vec![Segment::Key(name.to_string())]);
    let Some(open) = name.find('[') else {
        return whole();
    };
    let root = &name[..open];

    if root.is_empty() || !name[open..].contains(']') {
        return whole();
    }

    let mut segments = vec![Segment::Key(root.to_string())];
    let mut rest = &name[open..];

    while let Some(inner) = rest.strip_prefix('[') {
        let Some(close) = inner.find(']') else {
            break;
        };

        if segments.len() > MAX_DEPTH {
            return None;
        }

        segments.push(match &inner[..close] {
            "" => Segment::Push,
            key => Segment::Key(key.to_string()),
        });
        rest = &inner[close + 1..];
    }

    Some(segments)
}

/// The path of a field in dots, without its `[]`, as `photos` for `photos[]` and
/// `docs.resume` for `docs[resume]`. A path in dots stays as it is.
pub(crate) fn field_path(name: &str) -> String {
    segments(name)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|segment| match segment {
            Segment::Key(key) => Some(key),
            Segment::Push => None,
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// A field, while its form is read: a value, or the fields inside it.
enum Node {
    Value(Value),
    Fields {
        entries: indexmap::IndexMap<String, Node>,
        /// The index that `[]` gives next: one past the biggest index of a key.
        next: u64,
        /// Every key is an index, so a repeated name adds to the fields as to a list.
        listed: bool,
    },
}

impl Node {
    fn fields() -> Self {
        Node::Fields {
            entries: indexmap::IndexMap::new(),
            next: 0,
            listed: true,
        }
    }

    /// Tell if the field is a file, or has one inside.
    fn has_file(&self) -> bool {
        match self {
            Node::Value(value) => is_file(value),
            Node::Fields { entries, .. } => entries.values().any(Node::has_file),
        }
    }

    /// The JSON of the field: fields whose keys are all indexes are a list, in the order
    /// of their indexes, also with gaps, as a form that removed its first row sends
    /// `items[1]` and `items[2]`; the others are an object, in the order they came.
    fn finish(self) -> Value {
        let (entries, listed) = match self {
            Node::Value(value) => return value,
            Node::Fields {
                entries, listed, ..
            } => (entries, listed),
        };

        if listed && !entries.is_empty() {
            let mut items: Vec<(u64, Value)> = entries
                .into_iter()
                .filter_map(|(key, node)| index(&key).map(|index| (index, node.finish())))
                .collect();

            items.sort_by_key(|(index, _)| *index);

            return Value::Array(items.into_iter().map(|(_, value)| value).collect());
        }

        Value::Object(
            entries
                .into_iter()
                .map(|(key, node)| (key, node.finish()))
                .collect(),
        )
    }
}

/// The index of a key, as PHP reads it: `0` or a number without a zero in front.
fn index(key: &str) -> Option<u64> {
    if key.len() > 1 && key.starts_with('0') {
        return None;
    }

    key.parse()
        .ok()
        .filter(|_| key.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Tell if a value is the mark of a file of the form.
fn is_file(value: &Value) -> bool {
    value.get("$upload").is_some()
}

/// The fields of a query or of a form, while they are read, as Laravel for Rust:
/// `address[city]` is `{ "address": { "city": … } }`, `items[0][sku]` the `sku` of the
/// first item of `items`, and `tags[]` adds to the list `tags`. Keys that are all
/// indexes are a list, in their order. A repeated name is a list too, as in Node, and a
/// file is never replaced by a text.
#[derive(Default)]
pub(crate) struct Fields {
    entries: indexmap::IndexMap<String, Node>,
    /// A file was added, so a text must not replace it.
    files: bool,
}

impl Fields {
    /// Add a field.
    pub(crate) fn put(&mut self, name: &str, value: Value) {
        let Some(segments) = segments(name) else {
            return;
        };
        let file = is_file(&value);
        let files = self.files;

        self.files |= file;

        let Some((Segment::Key(root), rest)) = segments.split_first() else {
            return;
        };

        if rest.is_empty() {
            match self.entries.get_mut(root) {
                Some(existing) => repeat(existing, value, file, files),
                None => {
                    self.entries.insert(root.clone(), Node::Value(value));
                }
            }

            return;
        }

        let node = self
            .entries
            .entry(root.clone())
            .or_insert_with(Node::fields);

        put(node, rest, value, file, files);
    }

    /// The JSON object of the fields.
    pub(crate) fn finish(self) -> Value {
        Value::Object(
            self.entries
                .into_iter()
                .map(|(key, node)| (key, node.finish()))
                .collect(),
        )
    }
}

/// Add a value inside a field, at the path of the rest of its name.
fn put(mut node: &mut Node, segments: &[Segment], value: Value, file: bool, files: bool) {
    for (position, segment) in segments.iter().enumerate() {
        // A text never goes inside a file, and a field that was a text becomes fields.
        match node {
            Node::Value(old) if files && is_file(old) && !file => return,
            Node::Value(_) => *node = Node::fields(),
            Node::Fields { .. } => {}
        }

        let Node::Fields {
            entries,
            next,
            listed,
        } = node
        else {
            return;
        };
        let key = match segment {
            Segment::Push => {
                let key = next.to_string();

                *next = next.saturating_add(1);
                key
            }
            Segment::Key(key) => {
                match index(key) {
                    Some(index) => *next = (*next).max(index.saturating_add(1)),
                    None => *listed = false,
                }

                key.clone()
            }
        };

        if position + 1 == segments.len() {
            match entries.get_mut(&key) {
                Some(existing) => repeat(existing, value, file, files),
                None => {
                    entries.insert(key, Node::Value(value));
                }
            }

            return;
        }

        node = entries.entry(key).or_insert_with(Node::fields);
    }
}

/// A name that came before: the values become a list, as `a=1&a=2`. A file wins over a
/// text, and a text over fields that are not a list, as PHP.
fn repeat(existing: &mut Node, value: Value, file: bool, files: bool) {
    let held = files && existing.has_file();

    match existing {
        _ if held && !file => {}
        _ if file && !held => *existing = Node::Value(value),
        Node::Value(old) => {
            let old = old.take();
            let mut entries = indexmap::IndexMap::new();

            entries.insert("0".to_string(), Node::Value(old));
            entries.insert("1".to_string(), Node::Value(value));
            *existing = Node::Fields {
                entries,
                next: 2,
                listed: true,
            };
        }
        Node::Fields {
            entries,
            next,
            listed: true,
        } => {
            entries.insert(next.to_string(), Node::Value(value));
            *next = next.saturating_add(1);
        }
        Node::Fields { .. } => *existing = Node::Value(value),
    }
}

/// The body of a route with `.stream_body()`, kept for its method until `stream()` takes
/// it, and the error that stopped it, as a 413.
#[derive(Default)]
pub(crate) struct Streamed {
    /// The route reads its body in pieces.
    on: bool,
    frames: Mutex<Option<Frames>>,
    stopped: Mutex<Option<Exception>>,
}

/// What a request without `.stream_body()` has: one for all of them.
static UNUSED: LazyLock<Arc<Streamed>> = LazyLock::new(Arc::default);

impl Streamed {
    pub(crate) fn unused() -> Arc<Self> {
        Arc::clone(&UNUSED)
    }

    /// The body of a route with `.stream_body()`.
    pub(crate) fn new(frames: Frames) -> Self {
        Self {
            on: true,
            frames: Mutex::new(Some(frames)),
            stopped: Mutex::new(None),
        }
    }

    /// Take the body, once.
    pub(crate) fn take(self: &Arc<Self>) -> Result<BodyStream> {
        if !self.on {
            return Err(InternalServerException::new(
                "The route read its body before the middlewares. Give it `.stream_body()` to read it with `stream()`.",
            ));
        }

        let frames = self
            .frames
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| {
                InternalServerException::new("The body was already taken by `stream()`.")
            })?;

        Ok(BodyStream {
            frames,
            rest: Bytes::new(),
            streamed: Arc::clone(self),
        })
    }

    /// Let the body go, when the method returns without taking it.
    pub(crate) fn release(&self) {
        if !self.on {
            return;
        }

        drop(
            self.frames
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        );
    }

    /// The error that stopped the body, as a 413 or a 408, which the answer shows over the
    /// error of the code that read it.
    pub(crate) fn stopped(&self) -> Option<Exception> {
        if !self.on {
            return None;
        }

        self.stopped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn stop(&self, error: &Exception) {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner) = Some(error.clone());
    }
}

/// The body of a request, in pieces as they arrive, from `ctx.request.stream()` in a
/// route with `.stream_body()`. Read it with [`chunk()`](Self::chunk), or give it to what
/// takes an [`AsyncRead`], as `Storage::put_stream()`.
///
/// A body past the limit stops with a 413, and one that arrives too slowly with a 408,
/// which the answer shows even when the code that read it returned another error.
pub struct BodyStream {
    frames: Frames,
    rest: Bytes,
    streamed: Arc<Streamed>,
}

impl BodyStream {
    /// The next piece of the body, `None` at its end.
    ///
    /// # Errors
    ///
    /// A 413 past the limit of the route, a 408 when the body arrives too slowly, and a
    /// 400 when it cannot be read.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn count(ctx: Context) -> Result<Response> {
    ///     let mut body = ctx.request.stream()?;
    ///     let mut size = 0;
    ///
    ///     while let Some(chunk) = body.chunk().await? {
    ///         size += chunk.len();
    ///     }
    ///
    ///     ctx.response.send(json!({ "size": size }))
    /// }
    /// ```
    pub async fn chunk(&mut self) -> Result<Option<Bytes>> {
        if !self.rest.is_empty() {
            return Ok(Some(std::mem::take(&mut self.rest)));
        }

        match self.frames.next().await {
            Some(Ok(bytes)) => Ok(Some(bytes)),
            Some(Err(Stopped(error))) => {
                self.streamed.stop(&error);

                Err(error)
            }
            None => Ok(None),
        }
    }
}

impl AsyncRead for BodyStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();

        loop {
            if !this.rest.is_empty() {
                let piece = this.rest.split_to(this.rest.len().min(buf.remaining()));

                buf.put_slice(&piece);

                return Poll::Ready(Ok(()));
            }

            match std::task::ready!(this.frames.as_mut().poll_next(cx)) {
                Some(Ok(bytes)) => this.rest = bytes,
                Some(Err(Stopped(error))) => {
                    this.streamed.stop(&error);

                    return Poll::Ready(Err(io::Error::other(error.message.clone())));
                }
                None => return Poll::Ready(Ok(())),
            }
        }
    }
}

/// The pieces of the body, as [`chunk()`](BodyStream::chunk) gives them, so the answer
/// of a route may send them on with `ctx.response.try_download_stream()`.
impl futures_util::Stream for BodyStream {
    type Item = Result<Bytes>;

    fn poll_next(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();

        if !this.rest.is_empty() {
            return Poll::Ready(Some(Ok(std::mem::take(&mut this.rest))));
        }

        match std::task::ready!(this.frames.as_mut().poll_next(cx)) {
            Some(Ok(bytes)) => Poll::Ready(Some(Ok(bytes))),
            Some(Err(Stopped(error))) => {
                this.streamed.stop(&error);

                Poll::Ready(Some(Err(error)))
            }
            None => Poll::Ready(None),
        }
    }
}

impl fmt::Debug for BodyStream {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("BodyStream").finish_non_exhaustive()
    }
}
