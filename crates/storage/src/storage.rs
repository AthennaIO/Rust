use tokio::io::AsyncRead;

use crate::disk::{
    CopyFile, GetBuffer, GetSignedUrl, GetStream, List, MoveFile, Put, PutFromUrl, PutStream,
};
use crate::{Disk, DriverFactory, FileStream, StatResult, StorageError};

/// The files of the application, in the disks of `storage.disks`.
///
/// [`Storage::disk()`] gives a disk by its name. The other functions use the disk of
/// `storage.default`, from `STORAGE_DISK`.
///
/// # Examples
///
/// ```
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), athenna_storage::StorageError> {
/// use athenna_config::Config;
/// use athenna_storage::prelude::*;
///
/// Config::set("storage.disks.uploads", DiskConfig::fake()).unwrap();
///
/// let uploads = Storage::disk("uploads")?;
///
/// uploads.put("notes.txt", "hello").await?;
///
/// assert_eq!(uploads.get("notes.txt").await?, "hello");
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Storage;

impl Storage {
    /// The disk of a name of `storage.disks`. `default` is the disk of `storage.default`.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotConfigured`] when the disk is not in the
    /// configuration, [`StorageError::DriverNotFound`] when its driver does not exist, and
    /// with the error of its driver, as [`StorageError::MissingOption`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::Storage;
    ///
    /// assert_eq!(Storage::disk("fake").unwrap().name(), "fake");
    /// assert!(Storage::disk("nothing").is_err());
    /// ```
    pub fn disk(name: &str) -> Result<Disk, StorageError> {
        DriverFactory::fabricate(name)
    }

    /// [`Disk::exists()`] of the default disk.
    ///
    /// # Errors
    ///
    /// Fails when the default disk cannot be built or the driver cannot reach the files.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let exists = Storage::exists("users/1.png").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn exists(key: &str) -> Result<bool, StorageError> {
        Self::disk("default")?.exists(key).await
    }

    /// [`Disk::stat()`] of the default disk.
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
    /// let size = Storage::stat("users/1.png").await?.size;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn stat(key: &str) -> Result<StatResult, StorageError> {
        Self::disk("default")?.stat(key).await
    }

    /// [`Disk::get()`] of the default disk.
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
    /// let notes = Storage::get("notes.txt").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get(key: &str) -> Result<String, StorageError> {
        Self::disk("default")?.get(key).await
    }

    /// [`Disk::get_buffer()`] of the default disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let bytes = Storage::get_buffer("users/1.png").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn get_buffer(key: &str) -> GetBuffer {
        GetBuffer::of(Self::disk("default"), key)
    }

    /// [`Disk::get_stream()`] of the default disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let stream = Storage::get_stream("videos/1.mp4").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn get_stream(key: &str) -> GetStream {
        GetStream::of(Self::disk("default"), key)
    }

    /// [`Disk::put()`] of the default disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::put("notes.txt", "hello").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn put(key: &str, content: impl Into<Vec<u8>>) -> Put {
        Put::of(Self::disk("default"), key, content.into())
    }

    /// [`Disk::put_stream()`] of the default disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), Box<dyn std::error::Error>> {
    /// use athenna_storage::Storage;
    ///
    /// let file = tokio::fs::File::open("1.mp4").await?;
    ///
    /// Storage::put_stream("videos/1.mp4", file).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn put_stream(key: &str, stream: impl AsyncRead + Send + 'static) -> PutStream {
        PutStream::of(Self::disk("default"), key, FileStream::new(stream))
    }

    /// [`Disk::put_from_url()`] of the default disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::put_from_url("avatars/1.png", "https://example.com/a.png").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn put_from_url(key: &str, url: impl Into<String>) -> PutFromUrl {
        PutFromUrl::of(Self::disk("default"), key, url.into())
    }

    /// [`Disk::copy()`] of the default disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::copy("a.png", "b.png").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn copy(from: &str, to: &str) -> CopyFile {
        CopyFile::of(Self::disk("default"), from, to)
    }

    /// [`Disk::move_to()`] of the default disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::move_to("tmp/a.png", "a.png").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn move_to(from: &str, to: &str) -> MoveFile {
        MoveFile::of(Self::disk("default"), from, to)
    }

    /// [`Disk::delete()`] of the default disk.
    ///
    /// # Errors
    ///
    /// Fails when the default disk cannot be built or the file cannot be deleted.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::delete("users/1.png").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn delete(key: &str) -> Result<(), StorageError> {
        Self::disk("default")?.delete(key).await
    }

    /// [`Disk::delete_all()`] of the default disk.
    ///
    /// # Errors
    ///
    /// Fails when the default disk cannot be built or a file cannot be deleted.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// Storage::delete_all("users/1").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn delete_all(prefix: &str) -> Result<(), StorageError> {
        Self::disk("default")?.delete_all(prefix).await
    }

    /// [`Disk::list()`] of the default disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let page = Storage::list("users").limit(100).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn list(prefix: &str) -> List {
        List::of(Self::disk("default"), prefix)
    }

    /// [`Disk::url()`] of the default disk.
    ///
    /// # Errors
    ///
    /// Fails when the default disk cannot be built or has no URL.
    ///
    /// # Examples
    ///
    /// ```
    /// # fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let url = Storage::url("users/1.png")?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn url(key: &str) -> Result<String, StorageError> {
        Self::disk("default")?.url(key)
    }

    /// [`Disk::parse_url()`] of the default disk. `None` too when the default disk cannot
    /// be built.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::Storage;
    ///
    /// let key = Storage::parse_url("https://cdn.example.com/users/1.png");
    /// ```
    pub fn parse_url(url: &str) -> Option<String> {
        Self::disk("default").ok()?.parse_url(url)
    }

    /// [`Disk::get_signed_url()`] of the default disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run() -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Storage;
    ///
    /// let signed = Storage::get_signed_url("users/1.png").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn get_signed_url(key: &str) -> GetSignedUrl {
        GetSignedUrl::of(Self::disk("default"), key)
    }
}
