//! The store `memory`, and what every store does: TTL, `add`, `remember` and locks.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use athenna_cache::prelude::*;
use athenna_cache::{MemoryDriver, StoreFactory};
use athenna_common::Exception;
use athenna_config::Config;
use serde::{Deserialize, Serialize};

#[allow(clippy::unwrap_used)]
fn memory() -> Store {
    Cache::store("memory").unwrap()
}

#[allow(clippy::unwrap_used)]
fn store(name: &str, config: StoreConfig) -> Store {
    Config::set(&format!("cache.stores.{name}"), config).unwrap();
    Cache::store(name).unwrap()
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct User {
    id: u64,
    name: String,
}

#[tokio::test]
async fn a_value_is_read_back_as_the_type_asked() {
    let store = memory();
    let ana = User {
        id: 1,
        name: "Ana".into(),
    };

    store.set("name", "Ana").await.unwrap();
    store.set("count", 42).await.unwrap();
    store.set("user", &ana).await.unwrap();

    assert_eq!(
        store.get::<String>("name").await.unwrap().as_deref(),
        Some("Ana")
    );
    assert_eq!(store.get::<u64>("count").await.unwrap(), Some(42));
    assert_eq!(
        store.get::<String>("count").await.unwrap().as_deref(),
        Some("42")
    );
    assert_eq!(store.get::<User>("user").await.unwrap(), Some(ana));
    assert_eq!(store.get::<String>("missing").await.unwrap(), None);
}

#[tokio::test]
async fn a_value_that_does_not_convert_is_an_error_of_get() {
    let store = memory();

    store.set("count", "many").await.unwrap();

    let error = store.get::<u64>("count").await.unwrap_err();

    assert_eq!(
        error,
        CacheError::Decode {
            key: "count".into()
        }
    );
    assert!(!error.to_string().contains("many"));
}

#[tokio::test]
async fn has_answers_if_the_key_exists_even_with_an_empty_value() {
    let store = memory();

    store.set("empty", "").await.unwrap();
    store.set("zero", 0).await.unwrap();

    assert!(store.has("empty").await.unwrap());
    assert!(store.has("zero").await.unwrap());
    assert!(!store.has("missing").await.unwrap());
}

#[tokio::test]
async fn set_replaces_the_value_of_the_key() {
    let store = memory();

    store.set("name", "Ana").await.unwrap();
    store.set("name", "Lima").await.unwrap();

    assert_eq!(
        store.get::<String>("name").await.unwrap().as_deref(),
        Some("Lima")
    );
}

#[tokio::test]
async fn delete_removes_the_key_and_a_missing_key_is_no_error() {
    let store = memory();

    store.set("name", "Ana").await.unwrap();
    store.delete("name").await.unwrap();
    store.delete("never-written").await.unwrap();

    assert!(!store.has("name").await.unwrap());
}

#[tokio::test]
async fn pull_reads_the_value_and_deletes_it() {
    let store = memory();

    store.set("invite", "abc").await.unwrap();

    assert_eq!(
        store.pull::<String>("invite").await.unwrap().as_deref(),
        Some("abc")
    );
    assert_eq!(store.pull::<String>("invite").await.unwrap(), None);
    assert!(!store.has("invite").await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn two_pulls_at_once_never_read_the_same_value() {
    for round in 0..20 {
        let store = memory();
        let key = format!("invite:{round}");

        store.set(&key, "abc").await.unwrap();

        let pulls: Vec<_> = (0..16)
            .map(|_| {
                let store = store.clone();
                let key = key.clone();

                tokio::spawn(async move { store.pull::<String>(&key).await.unwrap() })
            })
            .collect();
        let mut read = 0;

        for pull in pulls {
            read += usize::from(pull.await.unwrap().is_some());
        }

        assert_eq!(read, 1);
    }
}

#[tokio::test]
async fn truncate_deletes_every_key_of_the_store() {
    let store = memory();

    store.set("a", 1).await.unwrap();
    store.set("b", 2).await.unwrap();
    store.truncate().await.unwrap();

    assert!(!store.has("a").await.unwrap());
    assert!(!store.has("b").await.unwrap());
}

#[tokio::test]
async fn each_store_has_its_own_values() {
    let sessions = store("sessions", StoreConfig::memory());

    memory().set("name", "Ana").await.unwrap();
    sessions.truncate().await.unwrap();

    assert!(!sessions.has("name").await.unwrap());
    assert!(memory().has("name").await.unwrap());
}

#[tokio::test]
async fn a_value_expires_after_its_ttl() {
    let store = memory();

    store
        .set("short", 1)
        .ttl(Duration::from_millis(50))
        .await
        .unwrap();
    store
        .set("long", 1)
        .ttl(Duration::from_secs(60))
        .await
        .unwrap();
    store.set("forever", 1).await.unwrap();

    tokio::time::sleep(Duration::from_millis(120)).await;

    assert!(!store.has("short").await.unwrap());
    assert!(store.has("long").await.unwrap());
    assert!(store.has("forever").await.unwrap());
}

#[tokio::test]
async fn a_set_without_ttl_uses_the_ttl_of_the_store() {
    let store = store(
        "short",
        StoreConfig::memory().ttl(Duration::from_millis(50)),
    );

    store.set("a", 1).await.unwrap();
    store
        .set("b", 1)
        .ttl(Duration::from_secs(60))
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_millis(120)).await;

    assert!(!store.has("a").await.unwrap());
    assert!(store.has("b").await.unwrap());
}

/// A key that expired, or that `truncate()` deleted, is missing for every method: a token
/// of one use that expired never comes back from `pull()`.
#[tokio::test]
async fn a_key_expired_or_truncated_is_missing_for_every_method() {
    let store = memory();

    for gone in ["expired", "truncated"] {
        let key = |method: &str| format!("{gone}:{method}");
        let old = store.lock(&key("lock"), Duration::from_millis(50));

        assert!(old.acquire().await.unwrap());

        for method in ["get", "has", "pull", "add"] {
            store
                .set(&key(method), "old")
                .ttl(Duration::from_millis(50))
                .await
                .unwrap();
        }

        match gone {
            "expired" => tokio::time::sleep(Duration::from_millis(120)).await,
            _ => store.truncate().await.unwrap(),
        }

        assert_eq!(
            store.get::<String>(&key("get")).await.unwrap(),
            None,
            "{gone}"
        );
        assert!(!store.has(&key("has")).await.unwrap(), "{gone}");
        assert_eq!(
            store.pull::<String>(&key("pull")).await.unwrap(),
            None,
            "{gone}"
        );
        assert!(store.add(&key("add"), "new").await.unwrap(), "{gone}");
        assert!(!old.release().await.unwrap(), "{gone}");

        let new = store.lock(&key("lock"), Duration::from_secs(5));

        assert!(new.acquire().await.unwrap(), "{gone}");
    }
}

#[tokio::test]
async fn a_value_just_written_in_a_full_store_is_always_kept() {
    let store = store("small", StoreConfig::memory().max_items(10));

    for index in 0..30 {
        let key = format!("key:{index}");

        store.set(&key, index).await.unwrap();

        assert!(store.has(&key).await.unwrap(), "{key}");
    }

    for index in 20..30 {
        assert!(store.has(&format!("key:{index}")).await.unwrap());
    }
}

#[tokio::test]
async fn a_value_bigger_than_max_entry_size_is_not_kept() {
    let store = store("tiny", StoreConfig::memory().max_entry_size(4));

    store.set("name", "Ana").await.unwrap();
    store.set("name", "Ana Lima").await.unwrap();

    assert!(!store.has("name").await.unwrap());
    assert!(!store.add("other", "Ana Lima").await.unwrap());
    assert!(store.add("other", "Ana").await.unwrap());
}

#[tokio::test]
async fn a_disabled_store_misses_every_read_and_drops_every_write() {
    let store = store("off", StoreConfig::memory().enabled(false));

    store.set("name", "Ana").await.unwrap();

    assert_eq!(store.get::<String>("name").await.unwrap(), None);
    assert_eq!(
        store
            .get::<String>("name")
            .await
            .unwrap()
            .unwrap_or("Lima".into()),
        "Lima"
    );
    assert!(!store.has("name").await.unwrap());
    assert_eq!(store.pull::<String>("name").await.unwrap(), None);
    assert!(store.add("name", "Ana").await.unwrap());
    store.delete("name").await.unwrap();
    store.truncate().await.unwrap();
}

#[tokio::test]
async fn add_keeps_the_value_only_when_the_key_is_missing() {
    let store = memory();

    assert!(store.add("paid", true).await.unwrap());
    assert!(!store.add("paid", false).await.unwrap());
    assert_eq!(store.get::<bool>("paid").await.unwrap(), Some(true));
}

#[tokio::test]
async fn add_keeps_the_value_again_after_its_ttl() {
    let store = memory();

    assert!(
        store
            .add("paid", true)
            .ttl(Duration::from_millis(50))
            .await
            .unwrap()
    );

    tokio::time::sleep(Duration::from_millis(120)).await;

    assert!(store.add("paid", true).await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn only_one_of_many_adds_at_once_wins() {
    let store = memory();
    let adds: Vec<_> = (0..64)
        .map(|_| {
            let store = store.clone();

            tokio::spawn(async move { store.add("webhook:1", true).await.unwrap() })
        })
        .collect();
    let mut won = 0;

    for add in adds {
        won += usize::from(add.await.unwrap());
    }

    assert_eq!(won, 1);
}

#[tokio::test]
async fn remember_keeps_the_value_of_the_function_once() {
    let store = memory();
    let calls = AtomicUsize::new(0);

    for _ in 0..3 {
        let count: u64 = store
            .remember("count", || async {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok::<_, Exception>(42)
            })
            .await
            .unwrap();

        assert_eq!(count, 42);
    }

    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

/// A service whose method uses `remember()` with its own fields.
struct Reports {
    total: u64,
}

impl Reports {
    async fn total(&self) -> Result<u64, Exception> {
        memory()
            .remember("reports:total", || async { Ok::<_, Exception>(self.total) })
            .ttl(Duration::from_secs(60))
            .await
    }
}

#[tokio::test]
async fn the_function_of_remember_may_borrow() {
    let reports = Reports { total: 7 };
    let name = String::from("Ana");
    let read: String = Cache::remember("name", || async { Ok::<_, Exception>(name.clone()) })
        .await
        .unwrap();

    assert_eq!(read, "Ana");
    assert_eq!(reports.total().await.unwrap(), 7);
}

#[tokio::test]
async fn a_function_that_fails_keeps_nothing() {
    let store = memory();
    let error = store
        .remember("count", || async {
            Err::<u64, _>(Exception::new("the database is down"))
        })
        .await
        .unwrap_err();

    assert_eq!(error.message, "the database is down");
    assert!(!store.has("count").await.unwrap());
}

#[tokio::test]
async fn remember_runs_the_function_again_for_a_value_that_does_not_convert() {
    let store = memory();

    store.set("count", "many").await.unwrap();

    let count: u64 = store
        .remember("count", || async { Ok::<_, Exception>(42) })
        .await
        .unwrap();

    assert_eq!(count, 42);
    assert_eq!(store.get::<u64>("count").await.unwrap(), Some(42));
}

#[tokio::test]
async fn the_value_of_remember_expires_after_its_ttl() {
    let store = memory();
    let _: u64 = store
        .remember("count", || async { Ok::<_, Exception>(1) })
        .ttl(Duration::from_millis(50))
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_millis(120)).await;

    assert!(!store.has("count").await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn many_remembers_at_once_run_the_function_once() {
    let calls = Arc::new(AtomicUsize::new(0));
    let remembers: Vec<_> = (0..32)
        .map(|_| {
            let calls = calls.clone();

            tokio::spawn(async move {
                memory()
                    .remember("slow", || async move {
                        calls.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        Ok::<_, Exception>(7_u64)
                    })
                    .await
                    .unwrap()
            })
        })
        .collect();

    for remember in remembers {
        assert_eq!(remember.await.unwrap(), 7);
    }

    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn one_owner_holds_a_lock_at_a_time() {
    let first = Cache::lock("invoices", Duration::from_secs(5));
    let second = Cache::lock("invoices", Duration::from_secs(5));

    assert_ne!(first.owner(), second.owner());
    assert!(first.acquire().await.unwrap());
    assert!(!second.acquire().await.unwrap());
    assert!(!second.release().await.unwrap());
    assert!(!second.acquire().await.unwrap());
    assert!(first.release().await.unwrap());
    assert!(second.acquire().await.unwrap());
}

#[tokio::test]
async fn a_lock_expires_after_its_ttl() {
    let first = Cache::lock("invoices", Duration::from_millis(50));
    let second = Cache::lock("invoices", Duration::from_secs(5));

    assert!(first.acquire().await.unwrap());

    tokio::time::sleep(Duration::from_millis(120)).await;

    assert!(second.acquire().await.unwrap());
    // The first owner no longer releases what the second one holds.
    assert!(!first.release().await.unwrap());
    assert!(
        !Cache::lock("invoices", Duration::from_secs(5))
            .acquire()
            .await
            .unwrap()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn only_one_of_many_locks_at_once_is_acquired() {
    let locks: Vec<_> = (0..64)
        .map(|_| {
            tokio::spawn(async move {
                Cache::lock("invoices", Duration::from_secs(5))
                    .acquire()
                    .await
                    .unwrap()
            })
        })
        .collect();
    let mut acquired = 0;

    for lock in locks {
        acquired += usize::from(lock.await.unwrap());
    }

    assert_eq!(acquired, 1);
}

#[tokio::test]
async fn get_runs_the_function_holding_the_lock_and_releases_it() {
    let lock = Cache::lock("invoices", Duration::from_secs(5));
    let sent = lock.get(|| async { Ok::<_, Exception>(3) }).await.unwrap();

    assert_eq!(sent, Some(3));
    assert!(lock.acquire().await.unwrap());

    let other = Cache::lock("invoices", Duration::from_secs(5));
    let calls = AtomicUsize::new(0);
    let skipped = other
        .get(|| async {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok::<_, Exception>(3)
        })
        .await
        .unwrap();

    assert_eq!(skipped, None);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn get_releases_the_lock_when_the_function_fails() {
    let lock = Cache::lock("invoices", Duration::from_secs(5));
    let error = lock
        .get(|| async { Err::<u64, _>(Exception::new("failed")) })
        .await
        .unwrap_err();

    assert_eq!(error.message, "failed");
    assert!(
        Cache::lock("invoices", Duration::from_secs(5))
            .acquire()
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn block_waits_until_the_lock_is_free() {
    let first = Cache::lock("invoices", Duration::from_secs(5));
    let second = Cache::lock("invoices", Duration::from_secs(5));

    first.acquire().await.unwrap();

    let releaser = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        first.release().await.unwrap()
    });

    second.block(Duration::from_secs(2)).await.unwrap();

    assert!(releaser.await.unwrap());
}

#[tokio::test]
async fn block_fails_when_the_lock_is_never_free() {
    let first = Cache::lock("invoices", Duration::from_secs(5));
    let second = Cache::lock("invoices", Duration::from_secs(5));

    first.acquire().await.unwrap();

    let started = Instant::now();
    let error = second.block(Duration::from_millis(250)).await.unwrap_err();

    assert_eq!(
        error,
        CacheError::LockTimeout {
            name: "invoices".into()
        }
    );
    assert!(started.elapsed() >= Duration::from_millis(250));
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(Exception::from(error).status, 423);
}

#[tokio::test]
async fn the_options_of_a_store_never_change_the_store_itself() {
    let store = memory();
    let short = store
        .with_options(|config| config.ttl(Duration::from_millis(50)))
        .unwrap();

    short.set("a", 1).await.unwrap();
    store.set("b", 1).await.unwrap();

    tokio::time::sleep(Duration::from_millis(120)).await;

    // The values are the same, since both are the store `memory`.
    assert!(!store.has("a").await.unwrap());
    assert!(store.has("b").await.unwrap());
    assert_eq!(store.config().ttl, None);
}

#[tokio::test]
async fn close_keeps_the_values() {
    let store = memory();

    store.set("a", 1).await.unwrap();
    store.close().await.unwrap();

    assert!(store.driver::<MemoryDriver>().is_some());
    assert!(
        StoreFactory::fabricate("memory")
            .unwrap()
            .has("a")
            .await
            .unwrap()
    );
}
