//! The files of a form, `multipart/form-data`. Each one goes to a temporary file of its
//! own, deleted at the end of its request.

use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};

use athenna_common::{Exception, Result, Value, json};
use bytes::Bytes;
use tempfile::TempPath;
use tokio::io::AsyncWriteExt;

use crate::body::{self, Frames, Stopped};
use crate::exceptions::{BadRequestException, PayloadTooLargeException};

/// How many bytes of the start of a file tell its type.
const SNIFFED_BYTES: usize = 8 * 1024;

/// The key of the object that stands for a file in the body.
pub(crate) const MARKER: &str = "$upload";

tokio::task_local! {
    /// The files of the request that runs now, for the validation of its body.
    static CURRENT: Arc<Uploads>;
}

/// The files of a request. Dropping the last copy deletes their temporary files, also
/// when the request stops in the middle of its body.
#[derive(Debug, Default)]
pub(crate) struct Uploads {
    pub(crate) files: Vec<UploadedFile>,
    temporary: Vec<TempPath>,
}

/// What a request without files has: one for all of them.
static NONE: LazyLock<Arc<Uploads>> = LazyLock::new(Arc::default);

impl Uploads {
    pub(crate) fn none() -> Arc<Self> {
        Arc::clone(&NONE)
    }

    /// The files of a field, or inside it: `photos` has `photos[]`, `photos[0]` and
    /// `photos[1]`.
    pub(crate) fn of<'a>(&'a self, field: &'a str) -> impl Iterator<Item = &'a UploadedFile> {
        let field = body::field_path(field);

        self.files.iter().filter(move |file| {
            file.inner
                .field
                .strip_prefix(field.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
    }
}

/// Run a future of a request, so the validation of its body finds its files.
pub(crate) fn scope<F: Future>(
    uploads: Arc<Uploads>,
    future: F,
) -> impl Future<Output = F::Output> {
    CURRENT.scope(uploads, future)
}

/// The file of the request that runs now, by the id in its body.
#[cfg(feature = "validator")]
fn current(id: &str) -> Option<UploadedFile> {
    CURRENT
        .try_with(|uploads| {
            uploads
                .files
                .iter()
                .find(|file| file.inner.id == id)
                .cloned()
        })
        .ok()
        .flatten()
}

/// A file received in a form, `multipart/form-data`, from `ctx.request.file()` or a
/// field of a validated struct.
///
/// It lives in a temporary file, deleted at the end of its request: keep it with
/// `store()`. Its type comes from its first bytes, never from the name that the client
/// gave it.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn update(ctx: Context) -> Result<Response> {
///     let Some(avatar) = ctx.request.file("avatar") else {
///         return ctx.response.status(422).send(json!({ "error": "Send an avatar." }));
///     };
///
///     ctx.response.send(json!({ "name": avatar.client_name(), "size": avatar.size() }))
/// }
/// ```
#[derive(Clone)]
pub struct UploadedFile {
    inner: Arc<Upload>,
}

/// What a request said and what its bytes showed about a file.
struct Upload {
    /// The random id of the file in the body.
    id: String,
    /// The field of the form, without `[]`.
    field: String,
    path: PathBuf,
    client_name: String,
    client_content_type: Option<String>,
    size: u64,
    content_type: Option<&'static str>,
    extension: Option<&'static str>,
}

impl fmt::Debug for UploadedFile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UploadedFile")
            .field("field", &self.inner.field)
            .field("client_name", &self.inner.client_name)
            .field("size", &self.inner.size)
            .field("content_type", &self.inner.content_type)
            .finish_non_exhaustive()
    }
}

impl UploadedFile {
    /// The path of the field of the form that sent the file, in dots and without `[]`,
    /// as `photos` for `photos[]` and `docs.resume` for `docs[resume]`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn store(ctx: Context) -> Result<Response> {
    ///     let first = ctx.request.all_files().first().map(|file| file.field().to_string());
    ///
    ///     ctx.response.send(json!({ "field": first }))
    /// }
    /// ```
    pub fn field(&self) -> &str {
        &self.inner.field
    }

    /// The name of the file in the computer of the client, as `Ana's photo.PNG`. Only
    /// its last part, without folders. The client chooses it: never use it as a path or
    /// to tell what the file is.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let name = ctx.request.file("avatar").map(|avatar| avatar.client_name().to_string());
    ///
    ///     ctx.response.send(json!({ "name": name }))
    /// }
    /// ```
    pub fn client_name(&self) -> &str {
        &self.inner.client_name
    }

    /// The extension of the name that the client gave, as `PNG`. The client chooses it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let extension = ctx.request.file("avatar").and_then(|avatar| {
    ///         avatar.client_extension().map(ToString::to_string)
    ///     });
    ///
    ///     ctx.response.send(json!({ "extension": extension }))
    /// }
    /// ```
    pub fn client_extension(&self) -> Option<&str> {
        client_extension(&self.inner.client_name)
    }

    /// The `Content-Type` that the client sent with the file. The client chooses it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let claimed = ctx.request.file("avatar").and_then(|avatar| {
    ///         avatar.client_content_type().map(ToString::to_string)
    ///     });
    ///
    ///     ctx.response.send(json!({ "claimed": claimed }))
    /// }
    /// ```
    pub fn client_content_type(&self) -> Option<&str> {
        self.inner.client_content_type.as_deref()
    }

    /// The size of the file, in bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let size = ctx.request.file("avatar").map_or(0, |avatar| avatar.size());
    ///
    ///     ctx.response.send(json!({ "size": size }))
    /// }
    /// ```
    pub fn size(&self) -> u64 {
        self.inner.size
    }

    /// The type of the file, from its first bytes, as `image/png`. `None` for a text
    /// format, as CSV, that has nothing in its bytes to tell it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let image = ctx
    ///         .request
    ///         .file("avatar")
    ///         .is_some_and(|avatar| avatar.content_type() == Some("image/png"));
    ///
    ///     ctx.response.send(json!({ "png": image }))
    /// }
    /// ```
    pub fn content_type(&self) -> Option<&'static str> {
        self.inner.content_type
    }

    /// The extension of the type of the file, from its first bytes, as `png`. `None`
    /// when `content_type()` is `None`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let extension = ctx.request.file("avatar").and_then(|avatar| avatar.extension());
    ///
    ///     ctx.response.send(json!({ "extension": extension }))
    /// }
    /// ```
    pub fn extension(&self) -> Option<&'static str> {
        self.inner.extension
    }

    /// Where the temporary file is, for a library that reads it by itself. It is deleted
    /// at the end of the request.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn import(ctx: Context) -> Result<Response> {
    ///     let lines = match ctx.request.file("contacts") {
    ///         Some(contacts) => std::fs::read_to_string(contacts.path())?.lines().count(),
    ///         None => 0,
    ///     };
    ///
    ///     ctx.response.send(json!({ "lines": lines }))
    /// }
    /// ```
    pub fn path(&self) -> &Path {
        &self.inner.path
    }

    /// Every byte of the file, in memory. For a big file, read it from `path()`.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read, as after the end of its request.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn import(ctx: Context) -> Result<Response> {
    ///     let Some(contacts) = ctx.request.file("contacts") else {
    ///         return ctx.response.status(422).send(json!({ "error": "Send the contacts." }));
    ///     };
    ///     let bytes = contacts.bytes().await?;
    ///
    ///     ctx.response.send(json!({ "rows": String::from_utf8_lossy(&bytes).lines().count() }))
    /// }
    /// ```
    pub async fn bytes(&self) -> Result<Bytes> {
        tokio::fs::read(&self.inner.path)
            .await
            .map(Bytes::from)
            .map_err(|_| self.gone())
    }

    /// Keep the file on a disk of `storage`, in a folder, with a random name and the
    /// extension of its type, as `avatars/9f1c….png`. A text, whose bytes tell no type,
    /// takes the extension of its name when it is `csv`, `tsv`, `txt` or `json`, and no
    /// other. A page, as HTML or XML, is kept as bytes, with no extension and the type
    /// `application/octet-stream`, so its script never runs from a public disk. `.disk()` chooses
    /// the disk, the default one without it, and `.await` gives the path of the file on
    /// the disk.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let Some(avatar) = ctx.request.file("avatar") else {
    ///         return ctx.response.status(422).send(json!({ "error": "Send an avatar." }));
    ///     };
    ///     let path = avatar.store("avatars").disk("public").await?;
    ///
    ///     ctx.response.send(json!({ "path": path }))
    /// }
    /// ```
    #[cfg(feature = "storage")]
    pub fn store(&self, folder: &str) -> StoreFile {
        let text = || {
            self.client_extension()
                .map(str::to_ascii_lowercase)
                .filter(|extension| TEXTS.contains(&extension.as_str()))
        };
        let sniffed = self.inner.extension.filter(|_| !self.is_page());
        let name = match sniffed.map(ToString::to_string).or_else(text) {
            Some(extension) => format!("{}.{extension}", uuid::Uuid::new_v4().simple()),
            None => uuid::Uuid::new_v4().simple().to_string(),
        };

        self.store_as(folder, &name)
    }

    /// Tell if a browser shows the file as a page, as HTML or XML: a disk keeps it as
    /// bytes, so its script never runs.
    #[cfg(feature = "storage")]
    fn is_page(&self) -> bool {
        self.inner
            .content_type
            .is_some_and(|content_type| PAGES.contains(&content_type))
    }

    /// Keep the file on a disk of `storage`, in a folder, with a name of your own. Never
    /// give it `client_name()`: the client chooses it, and it could replace the file of
    /// another user.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let Some(avatar) = ctx.request.file("avatar") else {
    ///         return ctx.response.status(422).send(json!({ "error": "Send an avatar." }));
    ///     };
    ///     let extension = avatar.extension().unwrap_or("png");
    ///     let path = avatar.store_as("avatars", &format!("7.{extension}")).disk("public").await?;
    ///
    ///     ctx.response.send(json!({ "path": path }))
    /// }
    /// ```
    #[cfg(feature = "storage")]
    pub fn store_as(&self, folder: &str, name: &str) -> StoreFile {
        let folder = folder.trim_matches('/');
        let key = match folder.is_empty() {
            true => name.to_string(),
            false => format!("{folder}/{name}"),
        };

        StoreFile {
            file: self.clone(),
            key,
            disk: None,
        }
    }

    /// The error of a file that cannot be read.
    pub(crate) fn gone(&self) -> Exception {
        Exception::new(format!(
            "The upload of `{}` cannot be read. It is deleted at the end of its request.",
            self.inner.field
        ))
    }

    /// The JSON that stands for the file in the body.
    pub(crate) fn marker(&self) -> Value {
        json!({
            MARKER: self.inner.id,
            "name": self.inner.client_name,
            "size": self.inner.size,
            "type": self.inner.client_content_type,
        })
    }

    /// The file of the request that runs now, from the JSON that stands for it.
    #[cfg(feature = "validator")]
    pub(crate) fn from_marker(value: &Value) -> Option<Self> {
        value.get(MARKER).and_then(Value::as_str).and_then(current)
    }
}

#[cfg(feature = "validator")]
impl athenna_validator::__private::Input for UploadedFile {
    /// Only a file of the request that runs now: a JSON that looks like one is not.
    fn read(value: &Value, cx: &mut athenna_validator::__private::Context) -> Option<Self> {
        let found = Self::from_marker(value);

        if found.is_none() {
            cx.report("file", None);
        }

        found
    }

    fn write(&self) -> Value {
        self.marker()
    }

    /// A file alone, of a form that sent it without `[]`, is a list of one.
    fn alone(value: &Value) -> bool {
        value.get("$upload").is_some_and(Value::is_string)
    }
}

#[cfg(feature = "validator")]
impl athenna_validator::__private::File for UploadedFile {
    fn size(&self) -> u64 {
        self.inner.size
    }

    fn client_name(&self) -> &str {
        &self.inner.client_name
    }

    fn content_type(&self) -> Option<&str> {
        self.inner.content_type
    }

    fn extension(&self) -> Option<&str> {
        self.inner.extension
    }
}

impl schemars::JsonSchema for UploadedFile {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("UploadedFile")
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string", "format": "binary" })
    }
}

/// Keeps an upload on a disk of `storage`, from [`UploadedFile::store()`]. `.await` runs
/// it and gives the path of the file on the disk.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn update(ctx: Context) -> Result<Response> {
///     let mut paths = Vec::new();
///
///     for photo in ctx.request.files("photos") {
///         paths.push(photo.store("photos").await?);
///     }
///
///     ctx.response.send(json!({ "paths": paths }))
/// }
/// ```
#[cfg(feature = "storage")]
#[derive(Debug)]
#[must_use = "an action does nothing until it is awaited"]
pub struct StoreFile {
    file: UploadedFile,
    key: String,
    disk: Option<String>,
}

#[cfg(feature = "storage")]
impl StoreFile {
    /// The disk of `storage` that keeps the file. Without it, the default disk.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     let path = match ctx.request.file("avatar") {
    ///         Some(avatar) => Some(avatar.store("avatars").disk("s3").await?),
    ///         None => None,
    ///     };
    ///
    ///     ctx.response.send(json!({ "path": path }))
    /// }
    /// ```
    pub fn disk(mut self, name: &str) -> Self {
        self.disk = Some(name.to_string());
        self
    }

    async fn run(self) -> Result<String> {
        let disk = athenna_storage::Storage::disk(self.disk.as_deref().unwrap_or("default"))?;
        let file = tokio::fs::File::open(self.file.path())
            .await
            .map_err(|_| self.file.gone())?;
        let mut put = disk.put_stream(&self.key, file);

        match self.file.content_type() {
            Some(_) if self.file.is_page() => put = put.content_type("application/octet-stream"),
            Some(content_type) => put = put.content_type(content_type),
            None => {}
        }

        put.await?;

        Ok(self.key)
    }
}

#[cfg(feature = "storage")]
impl std::future::IntoFuture for StoreFile {
    type Output = Result<String>;
    type IntoFuture = std::pin::Pin<Box<dyn Future<Output = Result<String>> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.run())
    }
}

/// The extension of a name, after its last dot.
fn client_extension(name: &str) -> Option<&str> {
    name.rsplit_once('.')
        .map(|(_, extension)| extension)
        .filter(|extension| !extension.is_empty())
}

/// What a form may have.
#[derive(Clone)]
pub(crate) struct FormLimits {
    /// The most bytes of all its fields, besides its files, with their names: the
    /// `body_limit` of the route.
    pub(crate) fields_bytes: usize,
    pub(crate) max_files: usize,
    pub(crate) max_fields: usize,
    /// The folder of the temporary files. `None` is the one of the system.
    pub(crate) folder: Option<PathBuf>,
}

/// Read a form with files: its fields go to the body, as strings, and each file to a
/// temporary file, which the body points to.
///
/// # Errors
///
/// Fails with a 413 past a limit, a 408 for a body too slow, and a 400 for a form that
/// cannot be read.
pub(crate) async fn read(
    frames: Frames,
    content_type: &str,
    limits: &FormLimits,
) -> Result<(Value, Uploads)> {
    let boundary = multer::parse_boundary(content_type)
        .map_err(|_| BadRequestException::new("The form has no boundary."))?;
    let pace = Arc::new(Pace::default());
    let mut multipart = multer::Multipart::new(paced(frames, Arc::clone(&pace)), boundary);
    // Made before the first byte: dropped, it deletes every file it has.
    let mut uploads = Uploads::default();
    let mut body = body::Fields::default();
    let mut fields = 0;
    let mut text_bytes = 0;
    let mut texts = |bytes: usize| {
        text_bytes += bytes;

        match text_bytes > limits.fields_bytes {
            true => Err(PayloadTooLargeException::new(format!(
                "The fields of the form are bigger than {} bytes.",
                limits.fields_bytes
            ))),
            false => Ok(()),
        }
    };

    while let Some(mut part) = multipart.next_field().await.map_err(failure)? {
        pace.progressed();

        let name = part.name().unwrap_or_default().to_string();

        // The names and the types are text of the form too.
        texts(
            name.len()
                + part.file_name().map_or(0, str::len)
                + part.content_type().map_or(0, |kind| kind.as_ref().len()),
        )?;

        let Some(client_name) = part.file_name().map(ToString::to_string) else {
            fields += 1;

            if fields > limits.max_fields {
                return Err(PayloadTooLargeException::new(format!(
                    "The form has more than {} fields.",
                    limits.max_fields
                )));
            }

            let mut text = Vec::new();

            while let Some(chunk) = part.chunk().await.map_err(failure)? {
                pace.progressed();
                texts(chunk.len())?;
                text.extend_from_slice(&chunk);
            }

            let text = String::from_utf8(text).map_err(|_| {
                BadRequestException::new("A field of the form is not valid UTF-8 text.")
            })?;

            body.put(&name, Value::String(text));
            continue;
        };

        let client_content_type = part.content_type().map(ToString::to_string);
        let first = part.chunk().await.map_err(failure)?;

        pace.progressed();

        // An input of a file that the user left empty.
        if client_name.is_empty() && first.as_ref().is_none_or(Bytes::is_empty) {
            continue;
        }

        if uploads.files.len() >= limits.max_files {
            return Err(PayloadTooLargeException::new(format!(
                "The form has more than {} files.",
                limits.max_files
            )));
        }

        let (file, path) = temporary(limits.folder.as_deref())?;
        let shown = path.to_path_buf();

        // Kept before the first write, so an error or a client that goes away deletes it.
        uploads.temporary.push(path);

        let mut file = tokio::fs::File::from_std(file);
        let mut head = Vec::new();
        let mut size = 0u64;
        let mut chunk = first;

        while let Some(data) = chunk {
            if head.len() < SNIFFED_BYTES {
                let missing = SNIFFED_BYTES - head.len();

                head.extend_from_slice(&data[..data.len().min(missing)]);
            }

            size += data.len() as u64;
            file.write_all(&data).await.map_err(|_| unsaved())?;
            chunk = part.chunk().await.map_err(failure)?;
            pace.progressed();
        }

        // The writes of tokio finish in the background: the method reads a whole file.
        file.flush().await.map_err(|_| unsaved())?;
        drop(file);

        let sniffed = infer::get(&head);
        let upload = UploadedFile {
            inner: Arc::new(Upload {
                id: uuid::Uuid::new_v4().simple().to_string(),
                field: body::field_path(&name),
                path: shown,
                client_name: last_part(&client_name).to_string(),
                client_content_type,
                size,
                content_type: sniffed.map(|kind| kind.mime_type()),
                extension: sniffed.map(|kind| kind.extension()),
            }),
        };

        body.put(&name, upload.marker());
        uploads.files.push(upload);
    }

    Ok((body.finish(), uploads))
}

/// The types that a browser shows as a page, whose script runs: `store()` keeps them as
/// bytes, with no extension and the type `application/octet-stream`.
#[cfg(feature = "storage")]
const PAGES: [&str; 3] = ["text/html", "text/xml", "text/x-shellscript"];

/// The extensions of the texts that `store()` takes from the name of the client: their
/// bytes tell no type, and none of them runs in a browser.
#[cfg(feature = "storage")]
const TEXTS: [&str; 4] = ["csv", "tsv", "txt", "json"];

/// The most bytes that the form may send without a part or a piece of one, as the
/// headers of a part that never end.
const STALLED_BYTES: usize = 1024 * 1024;

/// How the reader of the form goes: what it received since it last gave something.
#[derive(Default)]
struct Pace {
    since: AtomicUsize,
    gave: AtomicBool,
}

impl Pace {
    /// The reader gave a part or a piece of one.
    fn progressed(&self) {
        self.since.store(0, Ordering::Relaxed);
    }
}

/// The bytes of the body, one frame at a time, so the reader of the form keeps in memory
/// only what it needs. A form that sends more than `STALLED_BYTES` without a part fails.
fn paced(frames: Frames, pace: Arc<Pace>) -> Frames {
    Box::pin(Paced { frames, pace })
}

struct Paced {
    frames: Frames,
    pace: Arc<Pace>,
}

impl futures_util::Stream for Paced {
    type Item = std::result::Result<Bytes, Stopped>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        use std::task::Poll;

        // One frame each time the reader asks: it reads what it has before the next one.
        if self.pace.gave.swap(false, Ordering::Relaxed) {
            cx.waker().wake_by_ref();

            return Poll::Pending;
        }

        if self.pace.since.load(Ordering::Relaxed) > STALLED_BYTES {
            return Poll::Ready(Some(Err(Stopped(PayloadTooLargeException::new(
                "A part of the form has headers too big.",
            )))));
        }

        let polled = self.frames.as_mut().poll_next(cx);

        if let Poll::Ready(Some(Ok(data))) = &polled {
            self.pace.since.fetch_add(data.len(), Ordering::Relaxed);
            self.pace.gave.store(true, Ordering::Relaxed);
        }

        polled
    }
}

/// A new temporary file, that only the user of the process reads.
fn temporary(folder: Option<&Path>) -> Result<(std::fs::File, TempPath)> {
    let mut builder = tempfile::Builder::new();

    builder.prefix("athenna-upload-");

    let file = match folder {
        Some(folder) => builder.tempfile_in(folder),
        None => builder.tempfile(),
    };

    file.map(tempfile::NamedTempFile::into_parts)
        .map_err(|_| unsaved())
}

fn unsaved() -> Exception {
    Exception::new("A file of the form could not be saved in the temporary folder.")
}

/// The last part of a name, without the folders of the computer of the client.
fn last_part(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or_default()
}

/// The answer to a form that could not be read: the error of the body, as a 413 or a
/// 408, or a 400.
fn failure(error: multer::Error) -> Exception {
    if let multer::Error::StreamReadFailed(source) = error
        && let Ok(stopped) = source.downcast::<Stopped>()
    {
        return stopped.0;
    }

    BadRequestException::new("The form could not be read.")
}

#[cfg(test)]
mod tests {
    use super::{client_extension, last_part};

    #[test]
    fn the_name_of_a_file_has_no_folders() {
        assert_eq!(last_part("../../etc/passwd"), "passwd");
        assert_eq!(last_part("C:\\Users\\Ana\\a.png"), "a.png");
        assert_eq!(last_part("a.png"), "a.png");
        assert_eq!(last_part("folder/"), "");
    }

    #[test]
    fn the_extension_is_after_the_last_dot() {
        assert_eq!(client_extension("photo.tar.GZ"), Some("GZ"));
        assert_eq!(client_extension("photo"), None);
        assert_eq!(client_extension("photo."), None);
    }
}
