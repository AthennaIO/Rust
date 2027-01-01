use std::collections::BTreeMap;
use std::fmt::{self, Debug};
use std::ops::{Bound, RangeBounds};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime};

use bytes::{Bytes, BytesMut};
use serde::{Deserialize, Serialize, Serializer};
use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};

/// The information of a file, from `stat()`.
///
/// # Examples
///
/// ```
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), athenna_storage::StorageError> {
/// use athenna_config::Config;
/// use athenna_storage::prelude::*;
///
/// # Config::set("storage.disks.docs", DiskConfig::fake()).unwrap();
/// Storage::disk("docs")?.put("a.txt", "hello").await?;
///
/// let stat = Storage::disk("docs")?.stat("a.txt").await?;
///
/// assert_eq!(stat.size, 5);
/// assert_eq!(stat.content_type.as_deref(), Some("text/plain"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct StatResult {
    /// The key of the file.
    pub key: String,
    /// The size, in bytes.
    pub size: u64,
    /// The MIME type, as `image/png`, when it is known.
    pub content_type: Option<String>,
    /// When it was last written.
    #[serde(serialize_with = "iso")]
    pub last_modified: Option<SystemTime>,
    /// The tag of the version of the file, from S3.
    pub etag: Option<String>,
    /// The metadata written with the file.
    pub metadata: BTreeMap<String, String>,
}

impl StatResult {
    /// The information of a file, for a driver of the project.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::StatResult;
    ///
    /// let stat = StatResult::new("a.txt", 5);
    ///
    /// assert_eq!(stat.size, 5);
    /// assert_eq!(stat.content_type.as_deref(), Some("text/plain"));
    /// ```
    pub fn new(key: impl Into<String>, size: u64) -> Self {
        let key = key.into();

        Self {
            content_type: mime(&key),
            key,
            size,
            last_modified: None,
            etag: None,
            metadata: BTreeMap::new(),
        }
    }
}

/// A file of `list()`.
///
/// # Examples
///
/// ```
/// use athenna_storage::ListFile;
///
/// let file = ListFile::new("a.txt", 5);
///
/// assert_eq!(file.key, "a.txt");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct ListFile {
    /// The key of the file.
    pub key: String,
    /// The size, in bytes.
    pub size: u64,
    /// When it was last written.
    #[serde(serialize_with = "iso")]
    pub last_modified: Option<SystemTime>,
}

impl ListFile {
    /// A file of a list, for a driver of the project.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::ListFile;
    ///
    /// assert_eq!(ListFile::new("a.txt", 5).size, 5);
    /// ```
    pub fn new(key: impl Into<String>, size: u64) -> Self {
        Self {
            key: key.into(),
            size,
            last_modified: None,
        }
    }
}

/// One page of `list()`.
///
/// # Examples
///
/// ```
/// use athenna_storage::{ListFile, ListResult};
///
/// let page = ListResult::new(vec![ListFile::new("a.txt", 5)], None);
///
/// assert_eq!(page.files.len(), 1);
/// assert_eq!(page.next_cursor, None);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[non_exhaustive]
pub struct ListResult {
    /// The files of the page, in the order of their keys.
    pub files: Vec<ListFile>,
    /// What `.cursor()` receives to read the next page. `None` on the last one.
    pub next_cursor: Option<String>,
}

impl ListResult {
    /// A page of a list, for a driver of the project.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::ListResult;
    ///
    /// assert!(ListResult::new(Vec::new(), None).files.is_empty());
    /// ```
    pub fn new(files: Vec<ListFile>, next_cursor: Option<String>) -> Self {
        Self { files, next_cursor }
    }
}

/// What a signed URL lets its holder do: read the file, or write it.
///
/// # Examples
///
/// ```
/// use athenna_storage::SignedUrlMethod;
///
/// assert_eq!(SignedUrlMethod::default(), SignedUrlMethod::Get);
/// assert_eq!(SignedUrlMethod::Put.as_str(), "put");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SignedUrlMethod {
    /// Download the file.
    #[default]
    Get,
    /// Upload the file, as from the browser.
    Put,
}

impl SignedUrlMethod {
    /// The name, in lowercase: `get` or `put`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::SignedUrlMethod;
    ///
    /// assert_eq!(SignedUrlMethod::Get.as_str(), "get");
    /// ```
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Put => "put",
        }
    }
}

/// A signed URL, from `get_signed_url()`.
///
/// # Examples
///
/// ```
/// use athenna_storage::{SignedUrlMethod, SignedUrlResult};
///
/// let signed = SignedUrlResult::new("https://example.com/a.txt", SignedUrlMethod::Get, "a.txt", "2026-01-01T00:05:00.000Z");
///
/// assert_eq!(signed.key, "a.txt");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct SignedUrlResult {
    /// The URL that the client calls.
    pub url: String,
    /// What the URL lets the client do.
    pub method: SignedUrlMethod,
    /// The key of the file.
    pub key: String,
    /// When the URL stops working, as an ISO text.
    pub expires_at: String,
}

impl SignedUrlResult {
    /// A signed URL, for a driver of the project.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{SignedUrlMethod, SignedUrlResult};
    ///
    /// let signed = SignedUrlResult::new("https://example.com/a.txt", SignedUrlMethod::Put, "a.txt", "2026-01-01T00:05:00.000Z");
    ///
    /// assert_eq!(signed.method, SignedUrlMethod::Put);
    /// ```
    pub fn new(
        url: impl Into<String>,
        method: SignedUrlMethod,
        key: impl Into<String>,
        expires_at: impl Into<String>,
    ) -> Self {
        Self {
            url: url.into(),
            method,
            key: key.into(),
            expires_at: expires_at.into(),
        }
    }
}

/// Who may read a file of S3, by the names of the ACLs of S3.
///
/// # Examples
///
/// ```
/// use athenna_storage::Acl;
///
/// assert_eq!(Acl::PublicRead.as_str(), "public-read");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Acl {
    /// Only the owner.
    Private,
    /// Anyone may read it.
    PublicRead,
    /// Anyone may read and write it.
    PublicReadWrite,
    /// Any account of AWS may read it.
    AuthenticatedRead,
    /// EC2 may read it, to start a machine.
    AwsExecRead,
    /// The owner of the bucket may read it.
    BucketOwnerRead,
    /// The owner of the bucket may do anything with it.
    BucketOwnerFullControl,
}

impl Acl {
    /// The name that S3 receives, as `public-read`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::Acl;
    ///
    /// assert_eq!(Acl::BucketOwnerFullControl.as_str(), "bucket-owner-full-control");
    /// ```
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::PublicRead => "public-read",
            Self::PublicReadWrite => "public-read-write",
            Self::AuthenticatedRead => "authenticated-read",
            Self::AwsExecRead => "aws-exec-read",
            Self::BucketOwnerRead => "bucket-owner-read",
            Self::BucketOwnerFullControl => "bucket-owner-full-control",
        }
    }
}

/// The part of a file to read: from `start`, until `end`, which is left out, or until the
/// end of the file.
///
/// # Examples
///
/// ```
/// use athenna_storage::ReadRange;
///
/// assert_eq!(ReadRange::new(0..1024), ReadRange { start: 0, end: Some(1024) });
/// assert_eq!(ReadRange::new(0..=1023), ReadRange { start: 0, end: Some(1024) });
/// assert_eq!(ReadRange::new(10..), ReadRange { start: 10, end: None });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadRange {
    /// The first byte.
    pub start: u64,
    /// The byte after the last one, or `None` for the end of the file.
    pub end: Option<u64>,
}

impl ReadRange {
    /// A range of Rust, as `0..1024`, `0..=1023` or `10..`. `0..1024` and
    /// `0..=1023` read the same bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::ReadRange;
    ///
    /// assert_eq!(ReadRange::new(..100).end, Some(100));
    /// ```
    pub fn new(range: impl RangeBounds<u64>) -> Self {
        let start = match range.start_bound() {
            Bound::Included(start) => *start,
            Bound::Excluded(start) => start.saturating_add(1),
            Bound::Unbounded => 0,
        };
        let end = match range.end_bound() {
            Bound::Included(end) => Some(end.saturating_add(1)),
            Bound::Excluded(end) => Some(*end),
            Bound::Unbounded => None,
        };

        Self { start, end }
    }

    /// The bytes of this range in `content`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::ReadRange;
    ///
    /// assert_eq!(ReadRange::new(1..3).slice(b"hello"), b"el");
    /// assert_eq!(ReadRange::new(3..).slice(b"hello"), b"lo");
    /// assert_eq!(ReadRange::new(9..).slice(b"hello"), b"");
    /// ```
    pub fn slice(self, content: &[u8]) -> &[u8] {
        let length = content.len() as u64;
        let start = self.start.min(length);
        let end = self.end.unwrap_or(length).clamp(start, length);

        content
            .get(start as usize..end as usize)
            .unwrap_or_default()
    }
}

/// How a file is written: its type and its metadata. A driver of the project receives
/// it in [`Driver::put()`](crate::Driver::put).
///
/// # Examples
///
/// ```
/// use athenna_storage::PutOptions;
///
/// let options = PutOptions::default();
///
/// assert_eq!(options.content_type, None);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PutOptions {
    /// The MIME type. The type of the extension of the key when it has none.
    pub content_type: Option<String>,
    /// The `Content-Disposition`, as `attachment; filename="a.pdf"`.
    pub content_disposition: Option<String>,
    /// The `Content-Encoding`, as `gzip`.
    pub content_encoding: Option<String>,
    /// The `Cache-Control`, as `max-age=31536000`.
    pub cache_control: Option<String>,
    /// The metadata of the file.
    pub metadata: BTreeMap<String, String>,
    /// Who may read the file, in S3.
    pub acl: Option<Acl>,
}

impl PutOptions {
    /// The MIME type of the file: the one given, the one of the extension of the key, or
    /// `application/octet-stream`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::PutOptions;
    ///
    /// assert_eq!(PutOptions::default().content_type_of("a.png"), "image/png");
    /// assert_eq!(PutOptions::default().content_type_of("a"), "application/octet-stream");
    /// ```
    pub fn content_type_of(&self, key: &str) -> String {
        self.content_type
            .clone()
            .or_else(|| mime(key))
            .unwrap_or_else(|| "application/octet-stream".into())
    }
}

/// How much of a stream was written, for `.on_progress()`.
///
/// # Examples
///
/// ```
/// use athenna_storage::PutProgress;
///
/// let progress = PutProgress::new(1024);
///
/// assert_eq!(progress.loaded, 1024);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[non_exhaustive]
pub struct PutProgress {
    /// The bytes written so far.
    pub loaded: u64,
    /// The size of the whole file, when it is known.
    pub total: Option<u64>,
    /// The part being sent, in S3.
    pub part: Option<u64>,
}

impl PutProgress {
    /// The progress after `loaded` bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::PutProgress;
    ///
    /// assert_eq!(PutProgress::new(10).part, None);
    /// ```
    pub fn new(loaded: u64) -> Self {
        Self {
            loaded,
            total: None,
            part: None,
        }
    }
}

/// What `.on_progress()` receives.
pub type OnProgress = Arc<dyn Fn(PutProgress) + Send + Sync>;

/// How a stream is written. A driver of the project receives it in
/// [`Driver::put_stream()`](crate::Driver::put_stream).
///
/// # Examples
///
/// ```
/// use athenna_storage::PutStreamOptions;
///
/// let options = PutStreamOptions::default();
///
/// assert_eq!(options.part_size, 5 * 1024 * 1024);
/// assert_eq!(options.queue_size, 4);
/// ```
#[derive(Clone)]
#[non_exhaustive]
pub struct PutStreamOptions {
    /// The type and the metadata of the file.
    pub put: PutOptions,
    /// The size of each part sent to S3, 5 MiB by default, which is the least S3 accepts.
    pub part_size: usize,
    /// How many parts are sent at the same time, 4 by default.
    pub queue_size: usize,
    /// Called as the stream is written.
    pub on_progress: Option<OnProgress>,
}

impl Default for PutStreamOptions {
    fn default() -> Self {
        Self {
            put: PutOptions::default(),
            part_size: 5 * 1024 * 1024,
            queue_size: 4,
            on_progress: None,
        }
    }
}

impl Debug for PutStreamOptions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PutStreamOptions")
            .field("put", &self.put)
            .field("part_size", &self.part_size)
            .field("queue_size", &self.queue_size)
            .field("on_progress", &self.on_progress.is_some())
            .finish()
    }
}

impl PutStreamOptions {
    /// Tell `.on_progress()` that `loaded` bytes were written.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::PutStreamOptions;
    ///
    /// PutStreamOptions::default().progress(1024);
    /// ```
    pub fn progress(&self, loaded: u64) {
        if let Some(on_progress) = &self.on_progress {
            on_progress(PutProgress::new(loaded));
        }
    }
}

/// Which page `list()` reads. A driver of the project receives it in
/// [`Driver::list()`](crate::Driver::list).
///
/// # Examples
///
/// ```
/// use athenna_storage::ListOptions;
///
/// assert_eq!(ListOptions::default().limit, 1000);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ListOptions {
    /// The most files of the page, 1000 by default.
    pub limit: usize,
    /// The `next_cursor` of the page before.
    pub cursor: Option<String>,
}

impl Default for ListOptions {
    fn default() -> Self {
        Self {
            limit: 1000,
            cursor: None,
        }
    }
}

/// How a URL is signed. A driver of the project receives it in
/// [`Driver::get_signed_url()`](crate::Driver::get_signed_url).
///
/// # Examples
///
/// ```
/// use std::time::Duration;
///
/// use athenna_storage::SignedUrlOptions;
///
/// assert_eq!(SignedUrlOptions::default().expires_in, Duration::from_secs(300));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SignedUrlOptions {
    /// Read or write the file.
    pub method: SignedUrlMethod,
    /// How long the URL works, 5 minutes by default.
    pub expires_in: Duration,
    /// For `Put`: the `Content-Type` that the upload must send.
    pub content_type: Option<String>,
    /// For `Get`: the `Content-Disposition` of the answer, as `attachment; filename="a.pdf"`.
    pub content_disposition: Option<String>,
    /// For `Get`: the `Content-Type` of the answer.
    pub response_content_type: Option<String>,
}

impl Default for SignedUrlOptions {
    fn default() -> Self {
        Self {
            method: SignedUrlMethod::Get,
            expires_in: Duration::from_secs(300),
            content_type: None,
            content_disposition: None,
            response_content_type: None,
        }
    }
}

impl SignedUrlOptions {
    /// When the URL stops working, as an ISO text.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::SignedUrlOptions;
    ///
    /// assert!(SignedUrlOptions::default().expires_at().ends_with('Z'));
    /// ```
    pub fn expires_at(&self) -> String {
        athenna_common::__private::iso_text(SystemTime::now() + self.expires_in)
    }
}

/// The bytes of a file as they arrive, from `get_stream()`. It is an [`AsyncRead`], so
/// `tokio::io::copy()` writes it anywhere, and a stream of pieces, so the answer of a
/// route sends it with `ctx.response.try_download_stream()` without the whole file in
/// memory.
///
/// # Examples
///
/// ```
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> std::io::Result<()> {
/// use athenna_storage::FileStream;
///
/// let stream = FileStream::from_bytes(b"hello".to_vec());
///
/// assert_eq!(stream.bytes().await?, b"hello");
/// # Ok(())
/// # }
/// ```
pub struct FileStream {
    /// What the bytes come from.
    reader: Pin<Box<dyn AsyncRead + Send>>,
    /// The piece that the stream reads now.
    piece: BytesMut,
}

impl FileStream {
    /// A stream of anything that reads bytes, as a file or the body of a request.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::FileStream;
    ///
    /// let stream = FileStream::new(std::io::Cursor::new(b"hello".to_vec()));
    /// ```
    pub fn new(reader: impl AsyncRead + Send + 'static) -> Self {
        Self {
            reader: Box::pin(reader),
            piece: BytesMut::new(),
        }
    }

    /// A stream of bytes already in memory.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::FileStream;
    ///
    /// let stream = FileStream::from_bytes(vec![1, 2, 3]);
    /// ```
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self::new(std::io::Cursor::new(bytes))
    }

    /// Read the whole stream into memory.
    ///
    /// # Errors
    ///
    /// Fails when the source of the bytes fails.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> std::io::Result<()> {
    /// use athenna_storage::FileStream;
    ///
    /// assert_eq!(FileStream::from_bytes(vec![1, 2]).bytes().await?, [1, 2]);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn bytes(mut self) -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();

        self.reader.read_to_end(&mut bytes).await?;

        Ok(bytes)
    }
}

impl AsyncRead for FileStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        self.reader.as_mut().poll_read(context, buffer)
    }
}

impl futures_util::Stream for FileStream {
    type Item = std::io::Result<Bytes>;

    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();

        if this.piece.capacity() == 0 {
            this.piece.reserve(PIECE);
        }

        match tokio_util::io::poll_read_buf(this.reader.as_mut(), context, &mut this.piece) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(0)) => Poll::Ready(None),
            Poll::Ready(Ok(_)) => Poll::Ready(Some(Ok(this.piece.split().freeze()))),
            Poll::Ready(Err(error)) => Poll::Ready(Some(Err(error))),
        }
    }
}

/// The most bytes of a piece of a [`FileStream`].
const PIECE: usize = 8 * 1024;

impl Debug for FileStream {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FileStream")
    }
}

/// The MIME type of the extension of a key.
pub(crate) fn mime(key: &str) -> Option<String> {
    athenna_common::Parser::path_to_mime(key).map(String::from)
}

/// A date as an ISO text in UTC, with milliseconds, such as `2024-05-01T12:30:00.000Z`.
fn iso<S: Serializer>(time: &Option<SystemTime>, serializer: S) -> Result<S::Ok, S::Error> {
    match time {
        Some(time) => serializer.serialize_str(&athenna_common::__private::iso_text(*time)),
        None => serializer.serialize_none(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json, to_value};

    use super::*;

    #[test]
    fn the_keys_of_the_json_are_in_snake_case() {
        let mut stat = StatResult::new("a.txt", 2);
        stat.content_type = Some("text/plain".to_string());
        let list = ListResult::new(vec![ListFile::new("a.txt", 2)], Some("a.txt".to_string()));
        let signed = SignedUrlResult::new(
            "https://example.com/a.txt",
            SignedUrlMethod::Put,
            "a.txt",
            "2026-01-01T00:05:00.000Z",
        );

        let stat = to_value(stat).unwrap();
        let list = to_value(list).unwrap();

        assert_eq!(stat["content_type"], "text/plain");
        assert_eq!(stat.get("last_modified"), Some(&Value::Null));
        assert_eq!(list["next_cursor"], "a.txt");
        assert_eq!(list["files"][0].get("last_modified"), Some(&Value::Null));
        assert_eq!(
            to_value(signed).unwrap(),
            json!({
                "url": "https://example.com/a.txt",
                "method": "put",
                "key": "a.txt",
                "expires_at": "2026-01-01T00:05:00.000Z",
            })
        );
    }
}
