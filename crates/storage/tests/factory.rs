//! How the disks find and build their drivers.

mod support;

use athenna_config::Config;
use athenna_storage::prelude::*;
use athenna_storage::{DriverFactory, FakeDriver, FsDriver};

#[test]
fn the_drivers_that_exist_are_listed() {
    let drivers = DriverFactory::available_drivers();

    assert!(drivers.contains(&"fake".to_string()));
    assert!(drivers.contains(&"fs".to_string()));
    assert_eq!(drivers.contains(&"s3".to_string()), cfg!(feature = "s3"));
}

#[test]
fn a_disk_that_is_not_configured_fails() {
    let error = Storage::disk("nothing").unwrap_err();

    assert_eq!(
        error,
        StorageError::NotConfigured {
            disk: "nothing".into()
        }
    );
    assert_eq!(
        error.to_string(),
        "the disk `nothing` is not in the configuration `storage.disks`"
    );
}

#[test]
fn a_default_disk_that_is_not_configured_fails_with_its_name() {
    Config::set("storage.default", "missing").unwrap();

    assert_eq!(
        Storage::disk("default").unwrap_err(),
        StorageError::NotConfigured {
            disk: "missing".into()
        }
    );
}

#[test]
fn a_driver_that_does_not_exist_fails() {
    support::disk("ftp", DiskConfig::new("ftp"));

    assert_eq!(
        Storage::disk("ftp").unwrap_err(),
        StorageError::DriverNotFound {
            driver: "ftp".into()
        }
    );
}

#[test]
fn default_is_the_disk_of_storage_default() {
    Config::set("storage.default", "fake").unwrap();

    let disk = Storage::disk("default").unwrap();

    assert_eq!(disk.name(), "fake");
    assert!(disk.driver::<FakeDriver>().is_some());
}

#[test]
fn the_same_disk_reuses_its_driver() {
    let first = Storage::disk("fake").unwrap();
    let second = Storage::disk("fake").unwrap();

    assert!(std::ptr::eq(
        first.driver::<FakeDriver>().unwrap(),
        second.driver::<FakeDriver>().unwrap()
    ));
}

#[test]
fn other_options_build_another_driver() {
    let disk = Storage::disk("fake").unwrap();
    let cdn = disk
        .with_options(|config| config.url("https://cdn.example.com".into()))
        .unwrap();

    assert!(!std::ptr::eq(
        disk.driver::<FakeDriver>().unwrap(),
        cdn.driver::<FakeDriver>().unwrap()
    ));
    assert_eq!(cdn.url("a.png").unwrap(), "https://cdn.example.com/a.png");
    assert_eq!(
        Storage::disk("fake").unwrap().url("a.png").unwrap(),
        "https://fake.storage/a.png"
    );
}

#[test]
fn a_new_configuration_builds_another_driver() {
    let first = Storage::disk("fake").unwrap();

    support::disk(
        "fake",
        DiskConfig::fake().url("https://cdn.example.com".into()),
    );

    let second = Storage::disk("fake").unwrap();

    assert!(!std::ptr::eq(
        first.driver::<FakeDriver>().unwrap(),
        second.driver::<FakeDriver>().unwrap()
    ));
}

#[test]
fn clear_cache_builds_the_drivers_again() {
    let first = Storage::disk("fake").unwrap();

    DriverFactory::clear_cache();

    let second = Storage::disk("fake").unwrap();

    assert!(!std::ptr::eq(
        first.driver::<FakeDriver>().unwrap(),
        second.driver::<FakeDriver>().unwrap()
    ));
}

#[tokio::test]
async fn a_project_creates_its_own_driver() {
    DriverFactory::create_driver("memory", FakeDriver::new);
    support::disk("memory", DiskConfig::new("memory"));

    let disk = Storage::disk("memory").unwrap();

    disk.put("a.txt", "hello").await.unwrap();

    assert_eq!(disk.get("a.txt").await.unwrap(), "hello");
    assert!(DriverFactory::available_drivers().contains(&"memory".to_string()));
}

#[tokio::test]
async fn a_method_that_the_driver_does_not_have_names_the_driver() {
    // `fs` signs URLs only for a disk with a `mount`.
    let error = Storage::disk("fs")
        .unwrap()
        .get_signed_url("a.txt")
        .await
        .unwrap_err();

    assert_eq!(
        error,
        StorageError::NotSupported {
            driver: "fs".into(),
            method: "get_signed_url without a mount"
        }
    );
}

#[test]
fn a_disk_without_an_option_of_its_driver_fails() {
    support::disk("local", DiskConfig::new("fs"));

    assert_eq!(
        Storage::disk("local").unwrap_err(),
        StorageError::MissingOption {
            driver: "fs".into(),
            option: "root"
        }
    );
    assert!(Storage::disk("fs").unwrap().driver::<FsDriver>().is_some());
}

#[test]
fn the_credentials_reach_the_driver_through_the_configuration() {
    support::disk(
        "s3",
        DiskConfig::s3("photos".into()).credentials("AKIATEST".into(), "s3cr3t".into()),
    );

    let disk = Storage::disk("s3");
    let config = Config::get::<StorageConfig>();
    let s3 = &config.disks["s3"];

    assert_eq!(s3.key.as_ref().unwrap().expose(), "AKIATEST");
    assert_eq!(s3.secret.as_ref().unwrap().expose(), "s3cr3t");
    assert_eq!(disk.is_ok(), cfg!(feature = "s3"));
}
