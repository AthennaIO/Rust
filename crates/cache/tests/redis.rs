//! The store `redis`, against the Redis of the tests in the port 6382, which
//! `cargo xtask check` starts with Docker when none answers there.
//!
//! The tests run at the same time in one Redis: each one has a prefix of its own, and the
//! only test that truncates without a prefix has the database 15 for itself.

#![cfg(feature = "redis")]

use std::time::{Duration, Instant};

use athenna_cache::prelude::*;
use athenna_cache::{RedisDriver, StoreFactory};
use athenna_common::{Exception, Uuid};
use athenna_config::Config;
use redis::AsyncCommands;
use redis::aio::MultiplexedConnection;
use serde::{Deserialize, Serialize};

const URL: &str = "redis://127.0.0.1:6382";

/// A prefix that no other test uses.
fn unique() -> String {
    format!("test-{}", Uuid::new_v4())
}

/// The store `redis` in a database of the Redis of the tests.
#[allow(clippy::unwrap_used)]
fn redis(database: u32, prefix: &str) -> Store {
    let config = StoreConfig::redis(format!("{URL}/{database}")).prefix(prefix.to_string());

    Config::set("cache.stores.redis", config).unwrap();
    Cache::store("redis").unwrap()
}

/// A connection of its own to a database, to see what the store wrote.
#[allow(clippy::unwrap_used)]
async fn raw(database: u32) -> MultiplexedConnection {
    redis::Client::open(format!("{URL}/{database}"))
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap()
}

#[allow(clippy::unwrap_used)]
fn driver(store: &Store) -> &RedisDriver {
    store.driver::<RedisDriver>().unwrap()
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct User {
    id: u64,
    name: String,
}

#[tokio::test]
async fn the_connection_opens_on_the_first_command() {
    let store = redis(1, &unique());

    store.set("name", "Ana").await.unwrap();

    assert_eq!(
        store.get::<String>("name").await.unwrap().as_deref(),
        Some("Ana")
    );
}

#[tokio::test]
async fn a_closed_store_opens_its_connection_again_on_the_next_command() {
    let store = redis(1, &unique());

    store.set("name", "Ana").await.unwrap();
    store.close().await.unwrap();

    assert_eq!(
        store.get::<String>("name").await.unwrap().as_deref(),
        Some("Ana")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn the_commands_after_a_close_share_one_new_connection() {
    let store = redis(1, &unique());

    store.set("name", "Ana").await.unwrap();
    store.close().await.unwrap();

    let reads: Vec<_> = (0..20)
        .map(|_| {
            let store = store.clone();

            tokio::spawn(async move { store.get::<String>("name").await.unwrap() })
        })
        .collect();

    for read in reads {
        assert_eq!(read.await.unwrap().as_deref(), Some("Ana"));
    }
}

#[tokio::test]
async fn the_client_runs_what_the_cache_does_not_do() {
    let prefix = unique();
    let store = redis(1, &prefix);
    let redis = driver(&store);
    let mut connection = redis.client().await.unwrap();

    store.set("total", 2).await.unwrap();

    // As a script of Lua over the values of the store.
    let total: u64 = redis::Script::new("return redis.call('INCRBY', KEYS[1], ARGV[1])")
        .key(redis.key("total"))
        .arg(3)
        .invoke_async(&mut connection)
        .await
        .unwrap();

    assert_eq!(total, 5);
    assert_eq!(redis.key("total"), format!("{prefix}:total"));
    assert_eq!(store.get::<u64>("total").await.unwrap(), Some(5));
}

#[tokio::test]
async fn the_database_is_the_one_of_the_path_of_the_url() {
    let key = unique();
    let store = redis(3, "");

    store.set(&key, "Ana").await.unwrap();

    let written: Option<String> = raw(3).await.get(&key).await.unwrap();

    assert_eq!(driver(&store).database(), 3);
    assert_eq!(written.as_deref(), Some("Ana"));
}

#[tokio::test]
async fn the_database_of_the_query_of_the_url_is_used() {
    let key = unique();

    Config::set(
        "cache.stores.redis",
        StoreConfig::redis(format!("{URL}?database=4")),
    )
    .unwrap();

    let store = Cache::store("redis").unwrap();

    store.set(&key, "Ana").await.unwrap();

    let written: Option<String> = raw(4).await.get(&key).await.unwrap();

    assert_eq!(driver(&store).database(), 4);
    assert_eq!(written.as_deref(), Some("Ana"));
}

#[tokio::test]
async fn the_option_database_wins_over_the_url() {
    let key = unique();

    Config::set(
        "cache.stores.redis",
        StoreConfig::redis(format!("{URL}/3")).database(5),
    )
    .unwrap();

    let store = Cache::store("redis").unwrap();

    store.set(&key, "Ana").await.unwrap();

    let written: Option<String> = raw(5).await.get(&key).await.unwrap();

    assert_eq!(driver(&store).database(), 5);
    assert_eq!(written.as_deref(), Some("Ana"));
}

#[tokio::test]
async fn the_url_is_built_from_the_host_and_the_port_when_there_is_none() {
    let key = unique();
    let config = StoreConfig::new("redis")
        .host("127.0.0.1".into())
        .port(6382)
        .database(2);

    Config::set("cache.stores.redis", config).unwrap();

    let store = Cache::store("redis").unwrap();

    store.set(&key, "Ana").await.unwrap();

    let written: Option<String> = raw(2).await.get(&key).await.unwrap();

    assert_eq!(written.as_deref(), Some("Ana"));
}

#[tokio::test]
async fn a_text_is_written_as_it_is_and_the_rest_as_json() {
    let prefix = unique();
    let store = redis(1, &prefix);
    let mut raw = raw(1).await;

    store.set("name", "Ana").await.unwrap();
    store.set("count", 1).await.unwrap();
    store
        .set(
            "user",
            User {
                id: 1,
                name: "Ana".into(),
            },
        )
        .await
        .unwrap();

    let read = |key: &str| format!("{prefix}:{key}");
    let name: String = raw.get(read("name")).await.unwrap();
    let count: String = raw.get(read("count")).await.unwrap();
    let user: String = raw.get(read("user")).await.unwrap();

    assert_eq!(name, "Ana");
    assert_eq!(count, "1");
    assert_eq!(user, r#"{"id":1,"name":"Ana"}"#);
}

#[tokio::test]
async fn a_value_written_by_another_program_is_read() {
    let prefix = unique();
    let store = redis(1, &prefix);
    let mut raw = raw(1).await;

    let _: () = raw
        .set(format!("{prefix}:user"), r#"{"id":2,"name":"Lima"}"#)
        .await
        .unwrap();
    let _: () = raw.set(format!("{prefix}:code"), "482910").await.unwrap();

    assert_eq!(
        store.get::<User>("user").await.unwrap(),
        Some(User {
            id: 2,
            name: "Lima".into()
        })
    );
    assert_eq!(
        store.get::<String>("code").await.unwrap().as_deref(),
        Some("482910")
    );
    assert_eq!(store.get::<u64>("code").await.unwrap(), Some(482_910));
}

#[tokio::test]
async fn has_answers_if_the_key_exists_even_with_an_empty_value() {
    let store = redis(1, &unique());

    store.set("empty", "").await.unwrap();

    assert!(store.has("empty").await.unwrap());
    assert!(!store.has("missing").await.unwrap());
}

#[tokio::test]
async fn delete_and_pull_remove_the_key() {
    let store = redis(1, &unique());

    store.set("a", "Ana").await.unwrap();
    store.set("b", "Lima").await.unwrap();
    store.delete("a").await.unwrap();
    store.delete("never-written").await.unwrap();

    assert!(!store.has("a").await.unwrap());
    assert_eq!(
        store.pull::<String>("b").await.unwrap().as_deref(),
        Some("Lima")
    );
    assert_eq!(store.pull::<String>("b").await.unwrap(), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn two_pulls_at_once_never_read_the_same_value() {
    let store = redis(1, &unique());

    store.set("invite", "abc").await.unwrap();

    let pulls: Vec<_> = (0..16)
        .map(|_| {
            let store = store.clone();

            tokio::spawn(async move { store.pull::<String>("invite").await.unwrap() })
        })
        .collect();
    let mut read = 0;

    for pull in pulls {
        read += usize::from(pull.await.unwrap().is_some());
    }

    assert_eq!(read, 1);
}

#[tokio::test]
async fn a_value_lives_its_ttl_in_milliseconds() {
    let prefix = unique();
    let store = redis(1, &prefix);
    let mut raw = raw(1).await;

    store
        .set("short", 1)
        .ttl(Duration::from_millis(1500))
        .await
        .unwrap();
    store.set("forever", 1).await.unwrap();

    let short: i64 = raw.pttl(format!("{prefix}:short")).await.unwrap();
    let forever: i64 = raw.pttl(format!("{prefix}:forever")).await.unwrap();

    assert!(short > 1000 && short <= 1500, "{short}");
    assert_eq!(forever, -1);
}

#[tokio::test]
async fn a_set_without_ttl_uses_the_ttl_of_the_store() {
    let prefix = unique();
    let config = StoreConfig::redis(format!("{URL}/1"))
        .prefix(prefix.clone())
        .ttl(Duration::from_secs(60));

    Config::set("cache.stores.redis", config).unwrap();
    Cache::store("redis").unwrap().set("a", 1).await.unwrap();

    let ttl: i64 = raw(1).await.pttl(format!("{prefix}:a")).await.unwrap();

    assert!(ttl > 59_000 && ttl <= 60_000, "{ttl}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn only_one_of_many_adds_at_once_wins() {
    let store = redis(1, &unique());
    let adds: Vec<_> = (0..32)
        .map(|_| {
            let store = store.clone();

            tokio::spawn(async move {
                store
                    .add("webhook:1", true)
                    .ttl(Duration::from_secs(60))
                    .await
                    .unwrap()
            })
        })
        .collect();
    let mut won = 0;

    for add in adds {
        won += usize::from(add.await.unwrap());
    }

    assert_eq!(won, 1);
}

#[tokio::test]
async fn truncate_with_a_prefix_deletes_only_the_keys_of_the_prefix() {
    // `app` must not delete `app2:...`, and a `*` of the prefix matches only itself.
    let base = unique();
    let app = format!("{base}-a*b");
    let store = redis(1, &app);
    let mut raw = raw(1).await;

    store.set("name", "Ana").await.unwrap();

    let others = [
        format!("{base}-a*b2:name"),
        format!("{base}-aXb:name"),
        format!("{base}-a*b"),
    ];

    for key in &others {
        let _: () = raw.set(key, "Lima").await.unwrap();
    }

    store.truncate().await.unwrap();

    assert!(!store.has("name").await.unwrap());

    for key in &others {
        let kept: bool = raw.exists(key).await.unwrap();

        assert!(kept, "{key}");
    }
}

#[tokio::test]
async fn truncate_without_a_prefix_deletes_every_key_of_the_database() {
    let store = redis(15, "");
    let mut other = raw(14).await;
    let kept = unique();

    let _: () = other.set(&kept, "Lima").await.unwrap();

    for index in 0..1200 {
        store.set(&format!("key:{index}"), index).await.unwrap();
    }

    store.truncate().await.unwrap();

    let size: u64 = redis::cmd("DBSIZE")
        .query_async(&mut raw(15).await)
        .await
        .unwrap();
    let other_kept: bool = other.exists(&kept).await.unwrap();

    assert_eq!(size, 0);
    assert!(other_kept);
}

#[tokio::test]
async fn a_lock_is_released_only_by_its_owner() {
    let prefix = unique();
    let store = redis(1, &prefix);
    let first = store.lock("invoices", Duration::from_secs(5));
    let second = store.lock("invoices", Duration::from_secs(5));

    assert!(first.acquire().await.unwrap());
    assert!(!second.acquire().await.unwrap());
    assert!(!second.release().await.unwrap());

    let owner: String = raw(1)
        .await
        .get(format!("{prefix}:lock:invoices"))
        .await
        .unwrap();

    assert_eq!(owner, first.owner());
    assert!(first.release().await.unwrap());
    assert!(second.acquire().await.unwrap());
}

#[tokio::test]
async fn a_lock_expires_after_its_ttl() {
    let store = redis(1, &unique());
    let first = store.lock("invoices", Duration::from_millis(100));
    let second = store.lock("invoices", Duration::from_secs(5));

    assert!(first.acquire().await.unwrap());

    tokio::time::sleep(Duration::from_millis(250)).await;

    assert!(second.acquire().await.unwrap());
    assert!(!first.release().await.unwrap());
}

#[tokio::test]
async fn remember_keeps_the_value_in_redis() {
    let store = redis(1, &unique());
    let count: u64 = store
        .remember("count", || async { Ok::<_, Exception>(42) })
        .ttl(Duration::from_secs(60))
        .await
        .unwrap();

    assert_eq!(count, 42);
    assert_eq!(store.get::<u64>("count").await.unwrap(), Some(42));
}

#[tokio::test]
async fn a_redis_that_is_down_fails_each_command_without_the_password() {
    let config = StoreConfig::redis("redis://ana:s3cr3t-password@127.0.0.1:1/0".into());

    Config::set("cache.stores.redis", config).unwrap();

    let store = Cache::store("redis").unwrap();
    let started = Instant::now();
    let error = store.get::<String>("name").await.unwrap_err();

    assert!(matches!(error, CacheError::Redis { .. }), "{error:?}");
    assert!(started.elapsed() < Duration::from_secs(10));

    for shown in [
        error.to_string(),
        format!("{error:?}"),
        format!("{store:?}"),
        format!("{:?}", driver(&store)),
        Exception::from(error).to_json().to_string(),
    ] {
        assert!(!shown.contains("s3cr3t-password"), "{shown}");
        assert!(!shown.contains("ana:"), "{shown}");
    }
}

#[tokio::test]
async fn a_url_that_is_not_valid_fails_without_the_url() {
    let config = StoreConfig::redis("redis://ana:s3cr3t@127.0.0.1:6382/one".into());

    Config::set("cache.stores.redis", config).unwrap();

    let error = Cache::store("redis").unwrap_err();

    assert!(matches!(
        error,
        CacheError::InvalidOption {
            option: "database",
            ..
        }
    ));
    assert!(!error.to_string().contains("s3cr3t"));

    Config::set("cache.stores.redis", StoreConfig::redis("not a url".into())).unwrap();

    let error = StoreFactory::fabricate("redis").unwrap_err();

    assert!(matches!(
        error,
        CacheError::InvalidOption { option: "url", .. }
    ));
    assert!(!error.to_string().contains("not a url"));
}

#[tokio::test]
async fn the_stores_of_the_same_database_share_one_connection() {
    let store = redis(1, &unique());
    let other = store
        .with_options(|config| config.ttl(Duration::from_secs(60)).prefix(unique()))
        .unwrap();
    let id = |store: Store| async move {
        let mut connection = driver(&store).client().await.unwrap();

        redis::cmd("CLIENT")
            .arg("ID")
            .query_async::<u64>(&mut connection)
            .await
            .unwrap()
    };

    assert_eq!(id(store.clone()).await, id(other).await);
}

#[tokio::test]
async fn a_redis_that_never_answers_fails_each_command_in_3_seconds() {
    // It accepts the connection and never writes a byte.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    std::thread::spawn(move || {
        let _connections: Vec<_> = listener.incoming().collect();
    });

    Config::set(
        "cache.stores.redis",
        StoreConfig::redis(format!("redis://127.0.0.1:{port}")),
    )
    .unwrap();

    let store = Cache::store("redis").unwrap();

    for _ in 0..2 {
        let started = Instant::now();
        let error = store.get::<String>("name").await.unwrap_err();

        assert!(matches!(error, CacheError::Redis { .. }), "{error:?}");
        assert!(
            started.elapsed() < Duration::from_millis(3500),
            "{:?}",
            started.elapsed()
        );
    }
}
