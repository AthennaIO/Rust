//! The check of the disks when the application starts.

mod support;

use athenna_config::Config;
use athenna_ioc::prelude::*;
use athenna_storage::StorageProvider;
use athenna_storage::prelude::*;

#[tokio::test]
async fn the_default_disks_pass_the_check() {
    StorageProvider.register().await.unwrap();

    Storage::disk("fake")
        .unwrap()
        .put("a.txt", "x")
        .await
        .unwrap();
}

#[tokio::test]
async fn a_default_disk_that_does_not_exist_stops_the_application() {
    Config::set("storage.default", "nothing").unwrap();

    assert!(StorageProvider.register().await.is_err());
}

#[tokio::test]
async fn a_disk_that_cannot_be_built_stops_the_application() {
    support::disk("local", DiskConfig::new("fs"));

    assert!(StorageProvider.register().await.is_err());
}
