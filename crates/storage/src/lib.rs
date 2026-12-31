//! One API for local and S3 files.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io).

mod config;
mod disk;
mod driver;
mod drivers;
mod error;
mod key;
mod provider;
mod s3_url;
mod storage;
mod types;

/// What `http` uses to serve the disks of `fs` with a `mount`. A project uses
/// `Disk::get_signed_url()` instead.
#[doc(hidden)]
pub mod framework {
    /// The use of the key of the signed URLs of the files, derived from `APP_KEY`.
    pub const SIGNED_URL: &str = "athenna:storage:v1:signed-url";

    /// The path of a mount, as `/documents`, from `documents/` or `/documents`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::framework::mount_path;
    ///
    /// assert_eq!(mount_path("documents/"), "/documents");
    /// assert_eq!(mount_path("/"), "/");
    /// ```
    #[must_use]
    pub fn mount_path(mount: &str) -> String {
        format!("/{}", mount.trim().trim_matches('/'))
    }
}

pub use config::{DiskConfig, StorageConfig};
pub use disk::{
    CopyFile, Disk, GetBuffer, GetSignedUrl, GetStream, List, MoveFile, Put, PutFromUrl, PutStream,
};
pub use driver::{Driver, DriverFactory};
#[cfg(feature = "s3")]
pub use drivers::S3Driver;
pub use drivers::{FakeDriver, FsDriver};
pub use error::StorageError;
pub use provider::StorageProvider;
pub use s3_url::S3UrlHelper;
pub use storage::Storage;
pub use types::{
    Acl, FileStream, ListFile, ListOptions, ListResult, OnProgress, PutOptions, PutProgress,
    PutStreamOptions, ReadRange, SignedUrlMethod, SignedUrlOptions, SignedUrlResult, StatResult,
};

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{
        Acl, Disk, DiskConfig, FileStream, ListResult, SignedUrlMethod, SignedUrlResult,
        StatResult, Storage, StorageConfig, StorageError,
    };
}
