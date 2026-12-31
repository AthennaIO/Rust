use athenna_common::{Error, Exception};

/// What can go wrong with a file of a disk.
///
/// The messages have the key of the file and the names of the disks and drivers, never the
/// folder of the server, the bucket or a credential: [`StorageError::NotFound`] has the
/// status `404`, so its message may reach the client.
///
/// # Examples
///
/// ```
/// use athenna_storage::StorageError;
///
/// let error = StorageError::NotFound { key: "users/1.png".into() };
///
/// assert_eq!(error.to_string(), r#"the file "users/1.png" does not exist"#);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum StorageError {
    /// The file does not exist, or the key is a folder.
    #[error(r#"the file "{key}" does not exist"#)]
    #[exception(
        status = 404,
        code = "E_FILE_NOT_FOUND_ERROR",
        help = "Check the key, or call `exists()` before reading the file."
    )]
    NotFound {
        /// The key of the file.
        key: String,
    },

    /// The disk is not in `storage.disks`.
    #[error("the disk `{disk}` is not in the configuration `storage.disks`")]
    #[exception(
        code = "E_NOT_IMPLEMENTED_CONFIG_ERROR",
        help = "Add the disk to `storage.disks` in the configuration of storage."
    )]
    NotConfigured {
        /// The name of the disk.
        disk: String,
    },

    /// A disk uses a driver that does not exist.
    #[error("the driver `{driver}` does not exist")]
    #[exception(
        code = "E_NOT_FOUND_ERROR",
        help = "Use `fs` or `fake`, turn on the feature `s3` for `s3`, or create the driver with `DriverFactory::create_driver()`."
    )]
    DriverNotFound {
        /// The name of the driver.
        driver: String,
    },

    /// The driver of the disk cannot do this, as a signed URL of `fs`.
    #[error("the driver `{driver}` does not implement `{method}`")]
    #[exception(
        code = "E_NOT_IMPLEMENTED_DRIVER_METHOD_ERROR",
        help = "Use a driver that implements it, or create your own driver with `DriverFactory::create_driver()`."
    )]
    NotSupported {
        /// The name of the driver.
        driver: String,
        /// The name of the method.
        method: &'static str,
    },

    /// A disk does not have an option that its driver needs, as the bucket of `s3`.
    #[error("a disk of the driver `{driver}` has no `{option}`")]
    #[exception(help = "Add the option to the disk, as `DiskConfig::s3(bucket)`.")]
    MissingOption {
        /// The name of the driver.
        driver: String,
        /// The name of the option.
        option: &'static str,
    },

    /// The key leaves the disk, with `..`, or has a character that a key cannot have.
    #[error(r#"the key "{key}" is not valid: {reason}"#)]
    #[exception(
        status = 400,
        help = "Use a key inside the disk, as `users/1/photo.png`, without `..`, `\\` or the byte zero."
    )]
    InvalidKey {
        /// The key.
        key: String,
        /// Why.
        reason: &'static str,
    },

    /// A signed URL with more time than S3 accepts, 7 days.
    #[error("a signed URL lasts at most 7 days, and this one lasts {seconds} seconds")]
    #[exception(help = "Use `.expires_in()` with 7 days or less.")]
    ExpiresTooLate {
        /// The seconds asked.
        seconds: u64,
    },

    /// A URL of `fs` could not be signed, as without `APP_KEY`.
    #[error("the URL could not be signed: {reason}")]
    #[exception(help = "Set `APP_KEY`, and give the URL a time that the clock holds.")]
    Sign {
        /// Why.
        reason: String,
    },

    /// The disk failed to read or write a file.
    #[error(r#"the file "{key}" could not be read or written: {reason}"#)]
    #[exception(help = "Check the permissions and the space of the disk.")]
    Io {
        /// The key of the file.
        key: String,
        /// What the system said, without the folder of the server.
        reason: String,
    },

    /// S3 refused the request or could not be reached.
    #[error("S3 failed: {reason}")]
    #[exception(help = "Check the bucket, the region and the credentials of the disk.")]
    S3 {
        /// What S3 said, without the credentials.
        reason: String,
    },

    /// The URL of `put_from_url()` could not be downloaded.
    #[error("the URL could not be downloaded: {reason}")]
    #[exception(help = "Check the URL and whether the server answers.")]
    Download {
        /// Why.
        reason: String,
    },

    /// A fake disk made to fail with `DiskConfig::fake().fail(message)`.
    #[error("{message}")]
    #[exception(help = "The disk is a fake one that fails on purpose, for a test.")]
    Fake {
        /// The message of `fail()`.
        message: String,
    },
}

impl StorageError {
    /// The error of an I/O failure with a file, without the folder of the server.
    pub(crate) fn io(key: &str, error: &std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::NotFound => Self::NotFound { key: key.into() },
            _ => Self::Io {
                key: key.into(),
                reason: error.kind().to_string(),
            },
        }
    }
}
