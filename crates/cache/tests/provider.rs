//! The provider of cache: it checks the stores on the boot and closes them on the shutdown.

use athenna_cache::CacheProvider;
use athenna_cache::prelude::*;
use athenna_config::Config;
use athenna_ioc::prelude::*;

#[tokio::test]
async fn the_stores_of_the_configuration_pass_the_check() {
    CacheProvider.register().await.unwrap();
}

#[tokio::test]
async fn a_default_store_that_is_not_configured_stops_the_boot() {
    Config::set("cache.default", "files").unwrap();

    let error = CacheProvider.register().await.unwrap_err();

    assert_eq!(error.code, "E_NOT_IMPLEMENTED_CONFIG_ERROR");
}

#[tokio::test]
async fn a_store_whose_driver_does_not_exist_stops_the_boot() {
    Config::set("cache.stores.files", StoreConfig::new("files")).unwrap();

    let error = CacheProvider.register().await.unwrap_err();

    assert_eq!(error.code, "E_NOT_FOUND_DRIVER_ERROR");
}

#[cfg(feature = "redis")]
#[tokio::test]
async fn a_url_of_redis_that_is_not_valid_stops_the_boot_without_reaching_redis() {
    Config::set("cache.stores.redis", StoreConfig::redis("not a url".into())).unwrap();

    assert!(CacheProvider.register().await.is_err());
}

#[cfg(feature = "redis")]
#[tokio::test]
async fn the_shutdown_closes_the_stores_and_the_next_command_opens_them_again() {
    let config = StoreConfig::redis("redis://127.0.0.1:6382/1".into()).prefix("provider".into());

    Config::set("cache.stores.redis", config).unwrap();

    let store = Cache::store("redis").unwrap();

    store.set("name", "Ana").await.unwrap();
    CacheProvider.shutdown().await.unwrap();

    assert_eq!(
        store.get::<String>("name").await.unwrap().as_deref(),
        Some("Ana")
    );
    store.delete("name").await.unwrap();
}

#[tokio::test]
async fn the_shutdown_without_a_store_built_does_nothing() {
    CacheProvider.shutdown().await.unwrap();
}
