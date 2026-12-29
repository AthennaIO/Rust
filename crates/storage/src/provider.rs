use athenna_common::Result;
use athenna_config::Config;
use athenna_ioc::prelude::*;

use crate::{DriverFactory, StorageConfig, StorageError};

/// Checks the disks when the application starts, so a disk that cannot work stops it
/// there and not in the middle of a request: a `storage.default` that is not a disk, a
/// driver that does not exist, or a disk without an option of its driver, as the bucket
/// of `s3`. It never reaches S3.
///
/// The boot of the application runs it. A project never uses it.
///
/// # Examples
///
/// ```no_run
/// use athenna_ioc::prelude::*;
/// use athenna_storage::StorageProvider;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// athenna_config::Config::set("storage.default", "nothing").unwrap();
///
/// assert!(StorageProvider.register().await.is_err());
/// # }
/// ```
#[provider]
#[derive(Debug, Clone, Copy)]
pub struct StorageProvider;

impl Provider for StorageProvider {
    async fn register(&self) -> Result<()> {
        check()?;

        Ok(())
    }
}

/// Build the driver of each disk, and check the default one.
fn check() -> std::result::Result<(), StorageError> {
    let storage = Config::get::<StorageConfig>();

    if !storage.disks.contains_key(&storage.default) {
        return Err(StorageError::NotConfigured {
            disk: storage.default.clone(),
        });
    }

    for name in storage.disks.keys() {
        DriverFactory::fabricate(name)?;
    }

    Ok(())
}
