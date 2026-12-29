use std::fmt::{self, Debug};
use std::future::{Future, IntoFuture};
use std::ops::RangeBounds;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use athenna_common::{CommonError, HttpClient};
use tokio::io::AsyncRead;

use crate::driver::DynDriver;
use crate::{
    Acl, DiskConfig, Driver, DriverFactory, FileStream, ListOptions, ListResult, PutOptions,
    PutProgress, PutStreamOptions, ReadRange, SignedUrlMethod, SignedUrlOptions, SignedUrlResult,
    StatResult, Storage, StorageError, key,
};

/// What an action of a disk returns when it is awaited.
type Action<T> = Pin<Box<dyn Future<Output = Result<T, StorageError>> + Send>>;

/// The `.await` of an action runs its `run()`.
macro_rules! into_future {
    ($action:ty, $output:ty) => {
        impl IntoFuture for $action {
            type Output = Result<$output, StorageError>;
            type IntoFuture = Action<$output>;

            fn into_future(self) -> Self::IntoFuture {
                Box::pin(self.run())
            }
        }
    };
}

/// The options of how a file is written, for `put()`, `put_stream()` and `put_from_url()`.
macro_rules! put_options {
    ($action:ty, $($field:ident).+, $call:literal) => {
        impl $action {
            /// The MIME type of the file. Without it, the type of the extension of the key.
            ///
            /// # Examples
            ///
            /// ```
            /// # async fn run() -> Result<(), athenna_storage::StorageError> {
            /// # use athenna_storage::prelude::*;
            #[doc = concat!($call, ".content_type(\"text/plain\").await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn content_type(mut self, content_type: impl Into<String>) -> Self {
                self.$($field).+.content_type = Some(content_type.into());
                self
            }

            /// The `Content-Disposition` of the file, as `attachment; filename="a.pdf"`.
            ///
            /// # Examples
            ///
            /// ```
            /// # async fn run() -> Result<(), athenna_storage::StorageError> {
            /// # use athenna_storage::prelude::*;
            #[doc = concat!($call, ".content_disposition(\"attachment\").await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn content_disposition(mut self, content_disposition: impl Into<String>) -> Self {
                self.$($field).+.content_disposition = Some(content_disposition.into());
                self
            }

            /// The `Content-Encoding` of the file, as `gzip`.
            ///
            /// # Examples
            ///
            /// ```
            /// # async fn run() -> Result<(), athenna_storage::StorageError> {
            /// # use athenna_storage::prelude::*;
            #[doc = concat!($call, ".content_encoding(\"gzip\").await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn content_encoding(mut self, content_encoding: impl Into<String>) -> Self {
                self.$($field).+.content_encoding = Some(content_encoding.into());
                self
            }

            /// The `Cache-Control` of the file, as `max-age=31536000`.
            ///
            /// # Examples
            ///
            /// ```
            /// # async fn run() -> Result<(), athenna_storage::StorageError> {
            /// # use athenna_storage::prelude::*;
            #[doc = concat!($call, ".cache_control(\"max-age=31536000\").await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn cache_control(mut self, cache_control: impl Into<String>) -> Self {
                self.$($field).+.cache_control = Some(cache_control.into());
                self
            }

            /// A metadata of the file, which `stat()` reads back.
            ///
            /// # Examples
            ///
            /// ```
            /// # async fn run() -> Result<(), athenna_storage::StorageError> {
            /// # use athenna_storage::prelude::*;
            #[doc = concat!($call, ".metadata(\"owner\", \"7\").await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn metadata(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
                self.$($field).+.metadata.insert(name.into(), value.into());
                self
            }

            /// Who may read the file, in S3. The other drivers leave it out.
            ///
            /// # Examples
            ///
            /// ```
            /// # async fn run() -> Result<(), athenna_storage::StorageError> {
            /// # use athenna_storage::prelude::*;
            #[doc = concat!($call, ".acl(Acl::PublicRead).await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn acl(mut self, acl: Acl) -> Self {
                self.$($field).+.acl = Some(acl);
                self
            }
        }
    };
}

/// The options of how a stream is written, for `put_stream()` and `put_from_url()`.
macro_rules! stream_options {
    ($action:ty, $call:literal) => {
        impl $action {
            /// The size of each part sent to S3: 5 MiB by default, the least that S3 accepts.
            /// The memory of an upload is about the part times `queue_size()`.
            ///
            /// # Examples
            ///
            /// ```
            /// # async fn run() -> Result<(), athenna_storage::StorageError> {
            /// # use athenna_storage::prelude::*;
            #[doc = concat!($call, ".part_size(8 * 1024 * 1024).await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn part_size(mut self, bytes: usize) -> Self {
                self.options.part_size = bytes.max(5 * 1024 * 1024);
                self
            }

            /// How many parts are sent to S3 at the same time, 4 by default.
            ///
            /// # Examples
            ///
            /// ```
            /// # async fn run() -> Result<(), athenna_storage::StorageError> {
            /// # use athenna_storage::prelude::*;
            #[doc = concat!($call, ".queue_size(2).await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn queue_size(mut self, parts: usize) -> Self {
                self.options.queue_size = parts.max(1);
                self
            }

            /// Called as the bytes are written, with how many were written so far.
            ///
            /// # Examples
            ///
            /// ```
            /// # async fn run() -> Result<(), athenna_storage::StorageError> {
            /// # use athenna_storage::prelude::*;
            #[doc = concat!($call, ".on_progress(|progress| println!(\"{} bytes\", progress.loaded)).await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn on_progress(
                mut self,
                on_progress: impl Fn(PutProgress) + Send + Sync + 'static,
            ) -> Self {
                self.options.on_progress = Some(Arc::new(on_progress));
                self
            }
        }
    };
}

/// A disk of `storage.disks`, from [`Storage::disk()`]: where its files are, with its
/// driver. Cloning it is cheap.
///
/// # Examples
///
/// ```
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), athenna_storage::StorageError> {
/// use athenna_config::Config;
/// use athenna_storage::prelude::*;
///
/// Config::set("storage.disks.photos", DiskConfig::fake()).unwrap();
///
/// let photos = Storage::disk("photos")?;
///
/// photos.put("users/1.png", vec![1, 2, 3]).await?;
///
/// assert!(photos.exists("users/1.png").await?);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Disk {
    /// The name of the disk in `storage.disks`.
    name: String,
    /// Its configuration.
    config: Arc<DiskConfig>,
    /// Its driver.
    driver: Arc<dyn DynDriver>,
}

impl Debug for Disk {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Disk")
            .field("name", &self.name)
            .field("driver", &self.config.driver)
            .finish()
    }
}

impl Disk {
    pub(crate) fn new(name: &str, config: DiskConfig, driver: Arc<dyn DynDriver>) -> Self {
        Self {
            name: name.into(),
            config: Arc::new(config),
            driver,
        }
    }

    /// The name of the disk, as `s3`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::Storage;
    ///
    /// assert_eq!(Storage::disk("fake").unwrap().name(), "fake");
    /// ```
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The configuration of the disk.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::Storage;
    ///
    /// assert_eq!(Storage::disk("fake").unwrap().config().driver, "fake");
    /// ```
    pub fn config(&self) -> &DiskConfig {
        &self.config
    }

    /// The driver of the disk with its type, as `S3Driver` for its client of S3. `None`
    /// when the driver has another type.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{FakeDriver, FsDriver, Storage};
    ///
    /// let disk = Storage::disk("fake").unwrap();
    ///
    /// assert!(disk.driver::<FakeDriver>().is_some());
    /// assert!(disk.driver::<FsDriver>().is_none());
    /// ```
    pub fn driver<D: Driver>(&self) -> Option<&D> {
        self.driver.as_any().downcast_ref::<D>()
    }

    /// The same disk with other options, as another bucket. Its driver is built once for
    /// each set of options.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot be built with the options.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::Storage;
    ///
    /// let disk = Storage::disk("fake").unwrap().with_options(|config| config.url("https://cdn.example.com".into())).unwrap();
    ///
    /// assert_eq!(disk.url("a.png").unwrap(), "https://cdn.example.com/a.png");
    /// ```
    pub fn with_options(
        &self,
        change: impl FnOnce(DiskConfig) -> DiskConfig,
    ) -> Result<Self, StorageError> {
        DriverFactory::fabricate_with(&self.name, change(DiskConfig::clone(&self.config)))
    }

    /// If the file exists.
    ///
    /// # Errors
    ///
    /// Fails when the key is not valid or the driver cannot reach the files.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// if Storage::disk("s3")?.exists("users/1.png").await? {
    ///     println!("found");
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn exists(&self, key: &str) -> Result<bool, StorageError> {
        let key = key::file(key)?;

        tracing::debug!(disk = %self.name, key, "checking if the file exists");
        self.driver
            .exists(&key)
            .await
            .map_err(|error| self.named(error))
    }

    /// The size, the type, the date and the metadata of the file.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotFound`] when the file does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let stat = Storage::disk("s3")?.stat("users/1.png").await?;
    ///
    /// println!("{} bytes of {:?}", stat.size, stat.content_type);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn stat(&self, key: &str) -> Result<StatResult, StorageError> {
        let key = key::file(key)?;

        tracing::debug!(disk = %self.name, key, "reading the information of the file");
        self.driver
            .stat(&key)
            .await
            .map_err(|error| self.named(error))
    }

    /// The content of the file as text. A byte that is not UTF-8 becomes `�`.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotFound`] when the file does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let notes = Storage::disk("s3")?.get("notes.txt").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get(&self, key: &str) -> Result<String, StorageError> {
        let bytes = self.get_buffer(key).await?;

        Ok(match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
        })
    }

    /// The bytes of the file. `.range()` reads only a part of it.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let bytes = Storage::disk("s3")?.get_buffer("users/1.png").await?;
    /// let header = Storage::disk("s3")?.get_buffer("users/1.png").range(0..8).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn get_buffer(&self, key: &str) -> GetBuffer {
        GetBuffer::of(Ok(self.clone()), key)
    }

    /// The bytes of the file as they arrive, without keeping the file in memory.
    /// `.range()` reads only a part of it.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), Box<dyn std::error::Error>> {
    /// use athenna_storage::Storage;
    ///
    /// let mut stream = Storage::disk("s3")?.get_stream("videos/1.mp4").await?;
    /// let mut file = tokio::fs::File::create("1.mp4").await?;
    ///
    /// tokio::io::copy(&mut stream, &mut file).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn get_stream(&self, key: &str) -> GetStream {
        GetStream::of(Ok(self.clone()), key)
    }

    /// Write the file, replacing the one with the same key. Its type comes from
    /// `.content_type()` or from the extension of the key.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::disk("s3")?.put("notes.txt", "hello").await?;
    /// Storage::disk("s3")?.put("report", vec![1, 2, 3]).content_type("application/pdf").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn put(&self, key: &str, content: impl Into<Vec<u8>>) -> Put {
        Put::of(Ok(self.clone()), key, content.into())
    }

    /// Write the file from anything that reads bytes, as a file or the body of a request,
    /// without keeping it in memory. In S3, it is sent in parts.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), Box<dyn std::error::Error>> {
    /// use athenna_storage::Storage;
    ///
    /// let file = tokio::fs::File::open("1.mp4").await?;
    ///
    /// Storage::disk("s3")?.put_stream("videos/1.mp4", file).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn put_stream(&self, key: &str, stream: impl AsyncRead + Send + 'static) -> PutStream {
        PutStream::of(Ok(self.clone()), key, FileStream::new(stream))
    }

    /// Download a URL into the file, without keeping it in memory. Its type comes from
    /// `.content_type()` or from the answer of the URL.
    ///
    /// Never pass a URL that a user typed without checking it: the server would download
    /// anything its network reaches, as the internal addresses of the cloud.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::disk("s3")?.put_from_url("avatars/1.png", "https://example.com/a.png").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn put_from_url(&self, key: &str, url: impl Into<String>) -> PutFromUrl {
        PutFromUrl::of(Ok(self.clone()), key, url.into())
    }

    /// Copy the file to another key, with its type and its metadata. `.to_disk()` copies it
    /// to another disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::disk("s3")?.copy("a.png", "b.png").await?;
    /// Storage::disk("fs")?.copy("a.png", "backup/a.png").to_disk("s3").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn copy(&self, from: &str, to: &str) -> CopyFile {
        CopyFile::of(Ok(self.clone()), from, to)
    }

    /// Move the file to another key, replacing the one there. `.to_disk()` moves it to
    /// another disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::disk("s3")?.move_to("tmp/a.png", "a.png").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn move_to(&self, from: &str, to: &str) -> MoveFile {
        MoveFile::of(Ok(self.clone()), from, to)
    }

    /// Delete the file. A file that does not exist is not an error.
    ///
    /// # Errors
    ///
    /// Fails when the key is not valid or the file cannot be deleted.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::disk("s3")?.delete("users/1.png").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn delete(&self, key: &str) -> Result<(), StorageError> {
        let key = key::file(key)?;

        tracing::debug!(disk = %self.name, key, "deleting the file");
        self.driver
            .delete(&key)
            .await
            .map_err(|error| self.named(error))
    }

    /// Delete the files of a folder, with the files of its folders: `users` deletes
    /// `users/1.png`, never `users2.png`. `""` deletes every file of the disk.
    ///
    /// # Errors
    ///
    /// Fails when the folder is not valid or a file cannot be deleted.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::disk("s3")?.delete_all("users/1").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn delete_all(&self, prefix: &str) -> Result<(), StorageError> {
        let prefix = key::prefix(prefix)?;

        tracing::debug!(disk = %self.name, prefix, "deleting the files of the folder");
        self.driver
            .delete_all(&prefix)
            .await
            .map_err(|error| self.named(error))
    }

    /// One page of the files of a folder, with the files of its folders, in the order of
    /// their keys. `.limit()` is 1000 by default, and `.cursor()` receives the
    /// `next_cursor` of the page before.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let disk = Storage::disk("s3")?;
    /// let mut page = disk.list("users").limit(100).await?;
    ///
    /// while let Some(cursor) = page.next_cursor {
    ///     page = disk.list("users").limit(100).cursor(cursor).await?;
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn list(&self, prefix: &str) -> List {
        List::of(Ok(self.clone()), prefix)
    }

    /// The public URL of the file: the `url` of the disk with the key.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotSupported`] when the disk has no URL, as `fs`
    /// without `url`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::Storage;
    ///
    /// let url = Storage::disk("fake").unwrap().url("users/1 a.png").unwrap();
    ///
    /// assert_eq!(url, "https://fake.storage/users/1%20a.png");
    /// ```
    pub fn url(&self, key: &str) -> Result<String, StorageError> {
        let key = key::file(key)?;

        self.driver.url(&key).map_err(|error| self.named(error))
    }

    /// The key of a URL of [`Disk::url()`], or of a key. `None` when the URL is of
    /// another place.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::Storage;
    ///
    /// let disk = Storage::disk("fake").unwrap();
    ///
    /// assert_eq!(disk.parse_url("https://fake.storage/users/1%20a.png").as_deref(), Some("users/1 a.png"));
    /// assert_eq!(disk.parse_url("https://example.com/a.png"), None);
    /// ```
    pub fn parse_url(&self, url: &str) -> Option<String> {
        self.driver.parse_url(url)
    }

    /// A URL that lets its holder read the file, or write it with
    /// `.method(SignedUrlMethod::Put)`, for 5 minutes or `.expires_in()`, without
    /// credentials. Only `s3` and `fake` sign URLs.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use std::time::Duration;
    ///
    /// use athenna_storage::prelude::*;
    ///
    /// let upload = Storage::disk("s3")?
    ///     .get_signed_url("videos/1.mp4")
    ///     .method(SignedUrlMethod::Put)
    ///     .content_type("video/mp4")
    ///     .expires_in(Duration::from_secs(600))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn get_signed_url(&self, key: &str) -> GetSignedUrl {
        GetSignedUrl::of(Ok(self.clone()), key)
    }

    /// The error with the name of the driver, which a method of [`Driver`] does not know.
    fn named(&self, error: StorageError) -> StorageError {
        match error {
            StorageError::NotSupported { driver, method } if driver.is_empty() => {
                StorageError::NotSupported {
                    driver: self.config.driver.clone(),
                    method,
                }
            }
            error => error,
        }
    }

    /// If both are the same disk, with the same driver.
    fn same_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.driver, &other.driver)
    }
}

/// Reads a file into memory, from [`Disk::get_buffer()`]. `.await` runs it.
#[derive(Debug)]
#[must_use = "an action does nothing until it is awaited"]
pub struct GetBuffer {
    disk: Result<Disk, StorageError>,
    key: String,
    range: Option<ReadRange>,
}

impl GetBuffer {
    pub(crate) fn of(disk: Result<Disk, StorageError>, key: &str) -> Self {
        Self {
            disk,
            key: key.into(),
            range: None,
        }
    }

    /// Read only a part of the file: `0..1024`, `0..=1023` or `1024..`.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let header = Storage::disk("s3")?.get_buffer("users/1.png").range(0..8).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn range(mut self, range: impl RangeBounds<u64>) -> Self {
        self.range = Some(ReadRange::new(range));
        self
    }

    async fn run(self) -> Result<Vec<u8>, StorageError> {
        let disk = self.disk?;
        let key = key::file(&self.key)?;

        tracing::debug!(disk = %disk.name, key, "reading the file");

        if self
            .range
            .is_some_and(|range| range.end.is_some_and(|end| end <= range.start))
        {
            return disk
                .driver
                .stat(&key)
                .await
                .map(|_| Vec::new())
                .map_err(|error| disk.named(error));
        }

        disk.driver
            .get_buffer(&key, self.range)
            .await
            .map_err(|error| disk.named(error))
    }
}

into_future!(GetBuffer, Vec<u8>);

/// Reads a file as its bytes arrive, from [`Disk::get_stream()`]. `.await` runs it.
#[derive(Debug)]
#[must_use = "an action does nothing until it is awaited"]
pub struct GetStream {
    disk: Result<Disk, StorageError>,
    key: String,
    range: Option<ReadRange>,
}

impl GetStream {
    pub(crate) fn of(disk: Result<Disk, StorageError>, key: &str) -> Self {
        Self {
            disk,
            key: key.into(),
            range: None,
        }
    }

    /// Read only a part of the file: `0..1024`, `0..=1023` or `1024..`.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let stream = Storage::disk("s3")?.get_stream("videos/1.mp4").range(1024..).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn range(mut self, range: impl RangeBounds<u64>) -> Self {
        self.range = Some(ReadRange::new(range));
        self
    }

    async fn run(self) -> Result<FileStream, StorageError> {
        let disk = self.disk?;
        let key = key::file(&self.key)?;

        tracing::debug!(disk = %disk.name, key, "reading the file as a stream");

        if self
            .range
            .is_some_and(|range| range.end.is_some_and(|end| end <= range.start))
        {
            return disk
                .driver
                .stat(&key)
                .await
                .map(|_| FileStream::from_bytes(Vec::new()))
                .map_err(|error| disk.named(error));
        }

        disk.driver
            .get_stream(&key, self.range)
            .await
            .map_err(|error| disk.named(error))
    }
}

into_future!(GetStream, FileStream);

/// Writes a file, from [`Disk::put()`]. `.await` runs it.
#[derive(Debug)]
#[must_use = "an action does nothing until it is awaited"]
pub struct Put {
    disk: Result<Disk, StorageError>,
    key: String,
    content: Vec<u8>,
    options: PutOptions,
}

impl Put {
    pub(crate) fn of(disk: Result<Disk, StorageError>, key: &str, content: Vec<u8>) -> Self {
        Self {
            disk,
            key: key.into(),
            content,
            options: PutOptions::default(),
        }
    }

    async fn run(self) -> Result<(), StorageError> {
        let disk = self.disk?;
        let key = key::file(&self.key)?;

        tracing::debug!(disk = %disk.name, key, size = self.content.len(), "writing the file");
        disk.driver
            .put(&key, self.content, self.options)
            .await
            .map_err(|error| disk.named(error))
    }
}

put_options!(
    Put,
    options,
    "Storage::disk(\"s3\")?.put(\"a.txt\", \"hello\")"
);
into_future!(Put, ());

/// Writes a file from a stream, from [`Disk::put_stream()`]. `.await` runs it.
#[derive(Debug)]
#[must_use = "an action does nothing until it is awaited"]
pub struct PutStream {
    disk: Result<Disk, StorageError>,
    key: String,
    stream: FileStream,
    options: PutStreamOptions,
}

impl PutStream {
    pub(crate) fn of(disk: Result<Disk, StorageError>, key: &str, stream: FileStream) -> Self {
        Self {
            disk,
            key: key.into(),
            stream,
            options: PutStreamOptions::default(),
        }
    }

    async fn run(self) -> Result<(), StorageError> {
        let disk = self.disk?;
        let key = key::file(&self.key)?;

        tracing::debug!(disk = %disk.name, key, "writing the file from a stream");
        disk.driver
            .put_stream(&key, self.stream, self.options)
            .await
            .map_err(|error| disk.named(error))
    }
}

put_options!(
    PutStream,
    options.put,
    "Storage::disk(\"s3\")?.put_stream(\"a.txt\", tokio::io::empty())"
);
stream_options!(
    PutStream,
    "Storage::disk(\"s3\")?.put_stream(\"a.txt\", tokio::io::empty())"
);
into_future!(PutStream, ());

/// Downloads a URL into a file, from [`Disk::put_from_url()`]. `.await` runs it.
#[derive(Debug)]
#[must_use = "an action does nothing until it is awaited"]
pub struct PutFromUrl {
    disk: Result<Disk, StorageError>,
    key: String,
    url: String,
    options: PutStreamOptions,
}

impl PutFromUrl {
    pub(crate) fn of(disk: Result<Disk, StorageError>, key: &str, url: String) -> Self {
        Self {
            disk,
            key: key.into(),
            url,
            options: PutStreamOptions::default(),
        }
    }

    async fn run(mut self) -> Result<(), StorageError> {
        let disk = self.disk?;
        let key = key::file(&self.key)?;

        tracing::debug!(disk = %disk.name, key, "writing the file from a URL");

        let response =
            HttpClient::get(self.url)
                .stream()
                .await
                .map_err(|error| StorageError::Download {
                    reason: match error {
                        CommonError::HttpStatus { status, .. } => {
                            format!("the server answered {status}")
                        }
                        error => error.to_string(),
                    },
                })?;

        if !response.ok {
            return Err(StorageError::Download {
                reason: format!("the server answered {}", response.status_code),
            });
        }

        if self.options.put.content_type.is_none() {
            self.options.put.content_type = response
                .headers
                .get("content-type")
                .and_then(|value| value.split(';').next())
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty());
        }

        disk.driver
            .put_stream(&key, FileStream::new(response), self.options)
            .await
            .map_err(|error| disk.named(error))
    }
}

put_options!(
    PutFromUrl,
    options.put,
    "Storage::disk(\"s3\")?.put_from_url(\"a.png\", \"https://example.com/a.png\")"
);
stream_options!(
    PutFromUrl,
    "Storage::disk(\"s3\")?.put_from_url(\"a.png\", \"https://example.com/a.png\")"
);
into_future!(PutFromUrl, ());

/// Copies a file, from [`Disk::copy()`]. `.await` runs it.
#[derive(Debug)]
#[must_use = "an action does nothing until it is awaited"]
pub struct CopyFile {
    disk: Result<Disk, StorageError>,
    from: String,
    to: String,
    to_disk: Option<String>,
}

impl CopyFile {
    pub(crate) fn of(disk: Result<Disk, StorageError>, from: &str, to: &str) -> Self {
        Self {
            disk,
            from: from.into(),
            to: to.into(),
            to_disk: None,
        }
    }

    /// Copy the file to a key of another disk, as from `fs` to `s3`.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::disk("fs")?.copy("a.png", "backup/a.png").to_disk("s3").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn to_disk(mut self, disk: impl Into<String>) -> Self {
        self.to_disk = Some(disk.into());
        self
    }

    async fn run(self) -> Result<(), StorageError> {
        transfer(self.disk?, &self.from, &self.to, self.to_disk, false).await
    }
}

into_future!(CopyFile, ());

/// Moves a file, from [`Disk::move_to()`]. `.await` runs it.
#[derive(Debug)]
#[must_use = "an action does nothing until it is awaited"]
pub struct MoveFile {
    disk: Result<Disk, StorageError>,
    from: String,
    to: String,
    to_disk: Option<String>,
}

impl MoveFile {
    pub(crate) fn of(disk: Result<Disk, StorageError>, from: &str, to: &str) -> Self {
        Self {
            disk,
            from: from.into(),
            to: to.into(),
            to_disk: None,
        }
    }

    /// Move the file to a key of another disk, as from `fs` to `s3`.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::disk("fs")?.move_to("tmp/a.png", "a.png").to_disk("s3").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn to_disk(mut self, disk: impl Into<String>) -> Self {
        self.to_disk = Some(disk.into());
        self
    }

    async fn run(self) -> Result<(), StorageError> {
        transfer(self.disk?, &self.from, &self.to, self.to_disk, true).await
    }
}

into_future!(MoveFile, ());

/// Copy or move a file, in its disk or to another one. To another disk, the file goes as
/// a stream, with its type and its metadata.
async fn transfer(
    disk: Disk,
    from: &str,
    to: &str,
    to_disk: Option<String>,
    remove: bool,
) -> Result<(), StorageError> {
    let from = key::file(from)?;
    let to = key::file(to)?;
    let target = match to_disk {
        Some(name) => Some(Storage::disk(&name)?).filter(|target| !target.same_as(&disk)),
        None => None,
    };

    let Some(target) = target else {
        tracing::debug!(disk = %disk.name, from, to, remove, "copying the file");

        let done = match remove {
            true => disk.driver.move_to(&from, &to).await,
            false => disk.driver.copy(&from, &to).await,
        };

        return done.map_err(|error| disk.named(error));
    };

    tracing::debug!(disk = %disk.name, to_disk = %target.name, from, to, remove, "copying the file to another disk");

    let stat = disk
        .driver
        .stat(&from)
        .await
        .map_err(|error| disk.named(error))?;
    let stream = disk
        .driver
        .get_stream(&from, None)
        .await
        .map_err(|error| disk.named(error))?;
    let mut options = PutStreamOptions::default();

    options.put.content_type = stat.content_type;
    options.put.metadata = stat.metadata;

    target
        .driver
        .put_stream(&to, stream, options)
        .await
        .map_err(|error| target.named(error))?;

    if remove {
        disk.driver
            .delete(&from)
            .await
            .map_err(|error| disk.named(error))?;
    }

    Ok(())
}

/// Reads a page of files, from [`Disk::list()`]. `.await` runs it.
#[derive(Debug)]
#[must_use = "an action does nothing until it is awaited"]
pub struct List {
    disk: Result<Disk, StorageError>,
    prefix: String,
    options: ListOptions,
}

impl List {
    pub(crate) fn of(disk: Result<Disk, StorageError>, prefix: &str) -> Self {
        Self {
            disk,
            prefix: prefix.into(),
            options: ListOptions::default(),
        }
    }

    /// The most files of the page, 1000 by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let page = Storage::disk("s3")?.list("users").limit(10).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn limit(mut self, limit: usize) -> Self {
        self.options.limit = limit.max(1);
        self
    }

    /// Read the page after the one of this cursor, the `next_cursor` of a page.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(cursor: String) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let page = Storage::disk("s3")?.list("users").cursor(cursor).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn cursor(mut self, cursor: impl Into<String>) -> Self {
        self.options.cursor = Some(cursor.into()).filter(|cursor| !cursor.is_empty());
        self
    }

    async fn run(self) -> Result<ListResult, StorageError> {
        let disk = self.disk?;
        let prefix = key::prefix(&self.prefix)?;

        tracing::debug!(disk = %disk.name, prefix, "listing the files of the folder");
        disk.driver
            .list(&prefix, self.options)
            .await
            .map_err(|error| disk.named(error))
    }
}

into_future!(List, ListResult);

/// Signs a URL of a file, from [`Disk::get_signed_url()`]. `.await` runs it.
#[derive(Debug)]
#[must_use = "an action does nothing until it is awaited"]
pub struct GetSignedUrl {
    disk: Result<Disk, StorageError>,
    key: String,
    options: SignedUrlOptions,
}

impl GetSignedUrl {
    pub(crate) fn of(disk: Result<Disk, StorageError>, key: &str) -> Self {
        Self {
            disk,
            key: key.into(),
            options: SignedUrlOptions::default(),
        }
    }

    /// What the URL lets its holder do: [`SignedUrlMethod::Get`], the default, or
    /// [`SignedUrlMethod::Put`].
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::prelude::*;
    ///
    /// let upload = Storage::disk("s3")?.get_signed_url("a.png").method(SignedUrlMethod::Put).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn method(mut self, method: SignedUrlMethod) -> Self {
        self.options.method = method;
        self
    }

    /// How long the URL works: 5 minutes by default, and at most 7 days in S3.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use std::time::Duration;
    ///
    /// use athenna_storage::Storage;
    ///
    /// let signed = Storage::disk("s3")?.get_signed_url("a.png").expires_in(Duration::from_secs(3600)).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn expires_in(mut self, expires_in: Duration) -> Self {
        self.options.expires_in = expires_in;
        self
    }

    /// For [`SignedUrlMethod::Put`]: the `Content-Type` that the upload must send.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::prelude::*;
    ///
    /// let upload = Storage::disk("s3")?
    ///     .get_signed_url("a.png")
    ///     .method(SignedUrlMethod::Put)
    ///     .content_type("image/png")
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn content_type(mut self, content_type: impl Into<String>) -> Self {
        self.options.content_type = Some(content_type.into());
        self
    }

    /// For [`SignedUrlMethod::Get`]: the `Content-Disposition` of the answer, as
    /// `attachment; filename="a.pdf"`, so the browser downloads the file.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let signed = Storage::disk("s3")?
    ///     .get_signed_url("a.pdf")
    ///     .content_disposition(r#"attachment; filename="a.pdf""#)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn content_disposition(mut self, content_disposition: impl Into<String>) -> Self {
        self.options.content_disposition = Some(content_disposition.into());
        self
    }

    /// For [`SignedUrlMethod::Get`]: the `Content-Type` of the answer.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let signed = Storage::disk("s3")?.get_signed_url("a").response_content_type("text/plain").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn response_content_type(mut self, content_type: impl Into<String>) -> Self {
        self.options.response_content_type = Some(content_type.into());
        self
    }

    async fn run(self) -> Result<SignedUrlResult, StorageError> {
        let disk = self.disk?;
        let key = key::file(&self.key)?;

        tracing::debug!(disk = %disk.name, key, method = self.options.method.as_str(), "signing a URL of the file");
        disk.driver
            .get_signed_url(&key, self.options)
            .await
            .map_err(|error| disk.named(error))
    }
}

into_future!(GetSignedUrl, SignedUrlResult);
