//! The files of a folder, as `public/`, in `http.static_files`, served when no route has
//! the path.

use std::io::SeekFrom;
use std::path::{Path as StdPath, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use athenna_common::{Path, Result};
use athenna_config::Config;
use http::Method;
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::config::HttpConfig;
use crate::context::Context;
use crate::dispatch::matches_pattern;
use crate::response::Body;

/// The `Cache-Control` of some files of `http.static_files`, by the path inside the
/// folder. Its methods are the directives of `Cache-Control`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// let headers = CacheHeaders::new().public().max_age(365.days()).immutable();
///
/// assert_eq!(headers.value(), "public, max-age=31536000, immutable");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheHeaders {
    /// `public`: any cache may keep the answer, a CDN too.
    pub public: bool,
    /// `private`: only the browser may keep the answer.
    pub private: bool,
    /// `no-cache`: ask the server before using a kept answer.
    pub no_cache: bool,
    /// `no-store`: keep the answer nowhere.
    pub no_store: bool,
    /// `must-revalidate`: ask the server once the answer is old.
    pub must_revalidate: bool,
    /// `immutable`: the file never changes, as one with a hash in its name.
    pub immutable: bool,
    /// `max-age`: how long the answer is new.
    pub max_age: Option<Duration>,
    /// `s-maxage`: how long the answer is new in a shared cache, as a CDN.
    pub s_maxage: Option<Duration>,
}

impl CacheHeaders {
    /// No directive yet: each method adds one.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(CacheHeaders::new().no_store().value(), "no-store");
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Add `public`: any cache may keep the answer, a CDN too.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(CacheHeaders::new().public().value(), "public");
    /// ```
    #[must_use]
    pub fn public(mut self) -> Self {
        self.public = true;
        self
    }

    /// Add `private`: only the browser may keep the answer.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(CacheHeaders::new().private().value(), "private");
    /// ```
    #[must_use]
    pub fn private(mut self) -> Self {
        self.private = true;
        self
    }

    /// Add `no-cache`: ask the server before using a kept answer.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(CacheHeaders::new().no_cache().value(), "no-cache");
    /// ```
    #[must_use]
    pub fn no_cache(mut self) -> Self {
        self.no_cache = true;
        self
    }

    /// Add `no-store`: keep the answer nowhere.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(CacheHeaders::new().no_store().value(), "no-store");
    /// ```
    #[must_use]
    pub fn no_store(mut self) -> Self {
        self.no_store = true;
        self
    }

    /// Add `must-revalidate`: ask the server once the answer is old.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(CacheHeaders::new().must_revalidate().value(), "must-revalidate");
    /// ```
    #[must_use]
    pub fn must_revalidate(mut self) -> Self {
        self.must_revalidate = true;
        self
    }

    /// Add `immutable`: the file never changes, as one with a hash in its name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(CacheHeaders::new().immutable().value(), "immutable");
    /// ```
    #[must_use]
    pub fn immutable(mut self) -> Self {
        self.immutable = true;
        self
    }

    /// Add `max-age`: how long the answer is new.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(CacheHeaders::new().max_age(5.minutes()).value(), "max-age=300");
    /// ```
    #[must_use]
    pub fn max_age(mut self, age: Duration) -> Self {
        self.max_age = Some(age);
        self
    }

    /// Add `s-maxage`: how long the answer is new in a shared cache, as a CDN.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(CacheHeaders::new().s_maxage(1.hours()).value(), "s-maxage=3600");
    /// ```
    #[must_use]
    pub fn s_maxage(mut self, age: Duration) -> Self {
        self.s_maxage = Some(age);
        self
    }

    /// The value of `Cache-Control`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(CacheHeaders::new().private().no_cache().value(), "private, no-cache");
    /// ```
    pub fn value(&self) -> String {
        let flags = [
            (self.public, "public"),
            (self.private, "private"),
            (self.no_cache, "no-cache"),
            (self.no_store, "no-store"),
            (self.must_revalidate, "must-revalidate"),
        ];
        let mut directives: Vec<String> = flags
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, name)| (*name).to_string())
            .collect();

        if let Some(age) = self.max_age {
            directives.push(format!("max-age={}", age.as_secs()));
        }

        if let Some(age) = self.s_maxage {
            directives.push(format!("s-maxage={}", age.as_secs()));
        }

        if self.immutable {
            directives.push("immutable".to_string());
        }

        directives.join(", ")
    }
}

/// What happens to a path with a part that starts with a dot, as `/.well-known/` or
/// `/.env`, in `http.static_files.dotfiles`.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.static_files.dotfiles", Dotfiles::Ignore)?;
///
/// assert_eq!(Config::get::<HttpConfig>().static_files.dotfiles, Dotfiles::Ignore);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dotfiles {
    /// Serve it, as any other file.
    #[default]
    Allow,
    /// Answer with a 403.
    Deny,
    /// Answer as if it did not exist: the routes, then a 404.
    Ignore,
}

/// A file of the folder, found for a request without a route.
#[derive(Debug)]
pub(crate) struct StaticFile {
    path: PathBuf,
    /// A dotfile with `Dotfiles::Deny`: a 403.
    denied: bool,
    /// The path inside the folder, as `/build/app.js`.
    inside: String,
    size: u64,
    modified: SystemTime,
    /// For a file of a disk of `storage` with a `mount`: how it is answered.
    disk: Option<DiskFile>,
}

/// How a file of a disk is answered.
#[derive(Debug, Default)]
pub(crate) struct DiskFile {
    /// Only with a signed URL: no cache keeps it.
    private: bool,
    /// The `Content-Type` that the signed URL asks.
    content_type: Option<String>,
    /// The `Content-Disposition` that the signed URL asks.
    disposition: Option<String>,
}

/// The file of a request without a route, when `http.static_files` has it.
pub(crate) async fn find(method: &Method, path: &str) -> Option<StaticFile> {
    if *method != Method::GET && *method != Method::HEAD {
        return None;
    }

    let (root, prefix, dotfiles) = {
        let config = Config::get::<HttpConfig>();
        let files = &config.static_files;

        if !files.enabled {
            return None;
        }

        (
            files.root.clone().unwrap_or_else(|| Path::public("")),
            files.prefix.clone(),
            files.dotfiles,
        )
    };
    let prefix = format!("/{}", prefix.trim_matches('/'));
    let rest = if prefix == "/" {
        path
    } else {
        let rest = path.strip_prefix(&prefix)?;

        if !rest.is_empty() && !rest.starts_with('/') {
            return None;
        }

        rest
    };
    let parts = parts_of(rest)?;

    // Decided before the folder is read, so the answer never tells which dotfiles exist.
    if parts.iter().any(|part| part.starts_with('.')) {
        match dotfiles {
            Dotfiles::Allow => {}
            Dotfiles::Ignore => return None,
            Dotfiles::Deny => {
                return Some(StaticFile {
                    path: PathBuf::new(),
                    denied: true,
                    inside: format!("/{}", parts.join("/")),
                    size: 0,
                    modified: UNIX_EPOCH,
                    disk: None,
                });
            }
        }
    }

    file_of(&root, &parts, true).await
}

/// The parts of a path inside a folder, decoded. `None` with `.`, `..` or what a path
/// cannot have, which are never served.
fn parts_of(rest: &str) -> Option<Vec<String>> {
    let decoded = percent_decode_str(rest).decode_utf8().ok()?;
    let parts: Vec<String> = decoded
        .split('/')
        .filter(|part| !part.is_empty())
        .map(ToString::to_string)
        .collect();

    if parts
        .iter()
        .any(|part| part == "." || part == ".." || part.contains(['\\', '\0']))
    {
        return None;
    }

    Some(parts)
}

/// The file of the parts inside the folder, or its `index.html` for a folder when `index`.
async fn file_of(root: &StdPath, parts: &[String], index: bool) -> Option<StaticFile> {
    let root = tokio::fs::canonicalize(root).await.ok()?;
    let mut path = root.clone();

    path.extend(parts);

    let mut real = inside(&root, &path).await?;
    let mut metadata = tokio::fs::metadata(&real).await.ok()?;
    let mut inside_path = format!("/{}", parts.join("/"));

    if metadata.is_dir() && index {
        real = inside(&root, &real.join("index.html")).await?;
        metadata = tokio::fs::metadata(&real).await.ok()?;
        inside_path = format!("{}/index.html", inside_path.trim_end_matches('/'));
    }

    if !metadata.is_file() {
        return None;
    }

    Some(StaticFile {
        path: real,
        denied: false,
        inside: inside_path,
        size: metadata.len(),
        modified: metadata.modified().unwrap_or(UNIX_EPOCH),
        disk: None,
    })
}

/// The file of a request without a route nor a file of `public/`, in a disk of `fs` of
/// `storage` with a `mount`. A disk that is not public needs a URL of `get_signed_url()`:
/// without it, a 403, before the folder is read, so the answer never tells which files
/// exist.
#[cfg(feature = "storage")]
pub(crate) async fn mounted(method: &Method, uri: &http::Uri) -> Option<Result<StaticFile>> {
    if *method != Method::GET && *method != Method::HEAD {
        return None;
    }

    let path = uri.path();
    let disks: Vec<(String, String, bool)> = {
        let config = Config::get::<athenna_storage::StorageConfig>();

        config
            .disks
            .values()
            .filter(|disk| disk.driver == "fs")
            .filter_map(|disk| {
                let mount = athenna_storage::framework::mount_path(disk.mount.as_deref()?);

                Some((mount, disk.root.clone()?, disk.public))
            })
            .collect()
    };
    // The longest one, so `/documents/private` comes before `/documents`.
    let (mount, root, public) = disks
        .into_iter()
        .filter(|(mount, ..)| {
            mount == "/"
                || path
                    .strip_prefix(mount.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|(mount, ..)| mount.len())?;
    let rest = match mount.as_str() {
        "/" => path,
        mount => &path[mount.len()..],
    };
    let mut disk = DiskFile {
        private: !public,
        ..DiskFile::default()
    };

    if !public {
        let checked = crate::urls::check_raw(
            athenna_storage::framework::SIGNED_URL,
            path,
            uri.query(),
            &[],
        );

        match checked {
            Ok(pairs) => {
                for (key, value) in pairs {
                    match key.as_str() {
                        "response-content-type" => disk.content_type = Some(value),
                        "response-content-disposition" => disk.disposition = Some(value),
                        _ => {}
                    }
                }
            }
            Err(error) => return Some(Err(crate::urls::refused(error))),
        }
    }

    let parts = parts_of(rest)?;
    let mut file = file_of(StdPath::new(&root), &parts, false).await?;

    file.disk = Some(disk);

    Some(Ok(file))
}

/// The types that a browser shows as a page, whose script runs: a file of a disk with one
/// of them is downloaded, as `UploadedFile::store()` keeps them.
fn is_page(mime: &mime_guess::Mime) -> bool {
    matches!(
        mime.essence_str(),
        "text/html" | "text/xml" | "application/xml" | "application/xhtml+xml"
    )
}

/// The real path of a file, when it is inside the folder: a link that leaves it is not
/// followed.
async fn inside(root: &StdPath, path: &StdPath) -> Option<PathBuf> {
    let real = tokio::fs::canonicalize(path).await.ok()?;

    real.starts_with(root).then_some(real)
}

/// Answer with a file: whole, a part of it with `Range`, or a 304 when the client has it.
pub(crate) async fn serve(ctx: &Context, file: &StaticFile) -> Result<()> {
    if file.denied {
        return Err(crate::ForbiddenException::new("The file may not be read."));
    }

    let modified_ms = file
        .modified
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let etag = format!("W/\"{:x}-{modified_ms:x}\"", file.size);
    let last_modified = httpdate::fmt_http_date(file.modified);
    let cache = match &file.disk {
        Some(disk) if disk.private => "private, no-store".to_string(),
        Some(_) => "public, max-age=0".to_string(),
        None => cached(&file.inside),
    };
    let response = &ctx.response;

    response
        .safe_header("cache-control", &cache)
        .safe_header("etag", &etag)
        .safe_header("last-modified", &last_modified)
        .safe_header("accept-ranges", "bytes");

    if fresh(ctx, &etag, file.modified) {
        response.status(304).send(())?;

        return Ok(());
    }

    let mime = mime_guess::from_path(&file.path).first_or_octet_stream();
    let mut content_type = match mime.type_() {
        mime_guess::mime::TEXT => format!("{mime}; charset=utf-8"),
        _ => mime.to_string(),
    };

    // The files of the users: never run as a page of the application.
    if let Some(disk) = &file.disk {
        response.header("x-content-type-options", "nosniff").header(
            "content-security-policy",
            "default-src 'none'; style-src 'unsafe-inline'; sandbox",
        );

        match (&disk.content_type, is_page(&mime)) {
            (Some(asked), _) => content_type.clone_from(asked),
            (None, true) => {
                content_type = "application/octet-stream".to_string();
                response.header("content-disposition", "attachment");
            }
            (None, false) => {}
        }

        if let Some(disposition) = &disk.disposition {
            response.header("content-disposition", disposition);
        }
    }

    let mut opened = tokio::fs::File::open(&file.path)
        .await
        .map_err(|_| crate::NotFoundException::new("The file was not found."))?;
    let range = ctx
        .request
        .header("range")
        .filter(|_| same(ctx.request.header("if-range"), &etag, file.modified))
        .map(|range| range_of(range, file.size));

    match range {
        Some(Range::Unsatisfiable) => {
            response
                .status(416)
                .header("content-range", format!("bytes */{}", file.size))
                .send(())?;
        }
        Some(Range::Part(start, end)) => {
            let length = end - start + 1;

            opened
                .seek(SeekFrom::Start(start))
                .await
                .map_err(|_| crate::NotFoundException::new("The file was not found."))?;
            response
                .status(206)
                .header(
                    "content-range",
                    format!("bytes {start}-{end}/{}", file.size),
                )
                .header("content-length", length);
            response.answer(
                Body::Part(opened.take(length)),
                Some(&content_type),
                athenna_common::Value::Null,
            );
        }
        Some(Range::Whole) | None => {
            response.header("content-length", file.size);
            response.answer(
                Body::File(opened),
                Some(&content_type),
                athenna_common::Value::Null,
            );
        }
    }

    Ok(())
}

/// The `Cache-Control` of a file of `public/`, from `http.static_files.cache`.
fn cached(inside: &str) -> String {
    let config = Config::get::<HttpConfig>();

    config
        .static_files
        .cache
        .iter()
        .find(|(pattern, _)| {
            let pattern = format!("/{}", pattern.trim_start_matches('/'));

            matches_pattern(&pattern, inside)
        })
        .map_or_else(
            || "public, max-age=0".to_string(),
            |(_, headers)| headers.value(),
        )
}

/// Tell if the client already has the file: `If-None-Match` has its tag, or, without it,
/// `If-Modified-Since` is not older than it.
fn fresh(ctx: &Context, etag: &str, modified: SystemTime) -> bool {
    if let Some(tags) = ctx.request.header("if-none-match") {
        return tags
            .split(',')
            .map(str::trim)
            .any(|tag| tag == "*" || weak(tag) == weak(etag));
    }

    ctx.request
        .header("if-modified-since")
        .and_then(|since| httpdate::parse_http_date(since).ok())
        .is_some_and(|since| seconds(modified) <= seconds(since))
}

/// Tell if `If-Range` is missing or names this version of the file.
fn same(if_range: Option<&str>, etag: &str, modified: SystemTime) -> bool {
    let Some(value) = if_range else {
        return true;
    };

    if value.starts_with('"') || value.starts_with("W/") {
        return weak(value) == weak(etag);
    }

    httpdate::parse_http_date(value).is_ok_and(|since| seconds(modified) <= seconds(since))
}

fn weak(tag: &str) -> &str {
    tag.trim_start_matches("W/")
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// What `Range` asks for.
#[derive(Debug, PartialEq, Eq)]
enum Range {
    /// The whole file: a range that is not of bytes, or more than one range.
    Whole,
    /// From a byte to another, both included.
    Part(u64, u64),
    /// A range out of the file: 416.
    Unsatisfiable,
}

fn range_of(header: &str, size: u64) -> Range {
    let Some(spec) = header.trim().strip_prefix("bytes=") else {
        return Range::Whole;
    };

    if spec.contains(',') {
        return Range::Whole;
    }

    let Some((start, end)) = spec.trim().split_once('-') else {
        return Range::Whole;
    };
    let (start, end) = (start.trim(), end.trim());
    let range = match (start.parse::<u64>(), end.parse::<u64>()) {
        // The last bytes, as `-500`.
        (Err(_), Ok(last)) if start.is_empty() => {
            if last == 0 || size == 0 {
                return Range::Unsatisfiable;
            }

            (size.saturating_sub(last), size - 1)
        }
        (Ok(first), Err(_)) if end.is_empty() => (first, size.saturating_sub(1)),
        (Ok(first), Ok(last)) if first <= last => (first, last.min(size.saturating_sub(1))),
        _ => return Range::Whole,
    };

    if range.0 >= size {
        return Range::Unsatisfiable;
    }

    Range::Part(range.0, range.1)
}

#[cfg(test)]
mod tests {
    use super::{Range, range_of};

    #[test]
    fn a_range_is_read_as_the_browsers_send_it() {
        assert_eq!(range_of("bytes=0-99", 1000), Range::Part(0, 99));
        assert_eq!(range_of("bytes=900-", 1000), Range::Part(900, 999));
        assert_eq!(range_of("bytes=-100", 1000), Range::Part(900, 999));
        assert_eq!(range_of("bytes=-5000", 1000), Range::Part(0, 999));
        assert_eq!(range_of("bytes=500-5000", 1000), Range::Part(500, 999));
        assert_eq!(range_of("bytes=1000-", 1000), Range::Unsatisfiable);
        assert_eq!(range_of("bytes=0-1,5-9", 1000), Range::Whole);
        assert_eq!(range_of("items=0-1", 1000), Range::Whole);
        assert_eq!(range_of("bytes=9-1", 1000), Range::Whole);
    }
}
