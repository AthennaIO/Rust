//! A throttle with the store `redis`, against the Redis of the tests in the port 6382,
//! which `cargo xtask check` starts with Docker when none answers there.
//!
//! The throttles of these tests stand for different servers: each one has its own queue,
//! and only Redis joins them. Each test has a prefix of its own.

use std::time::{Duration, Instant};

use athenna_cache::redis::AsyncCommands;
use athenna_cache::{Cache, RedisDriver, Store, StoreConfig};
use athenna_common::prelude::*;
use athenna_config::Config;
use athenna_throttle::prelude::*;

const URL: &str = "redis://127.0.0.1:6382/1";

/// The store `throttle` in Redis, with a prefix that no other test uses.
#[allow(clippy::unwrap_used)]
fn redis() -> Store {
    let prefix = format!("test-{}", Uuid::new_v4());

    Config::set(
        "cache.stores.throttle",
        StoreConfig::redis(URL.into()).prefix(prefix),
    )
    .unwrap();
    Cache::store("throttle").unwrap()
}

/// A throttle that stands for one server.
fn server(key: &str) -> Throttle {
    Throttle::build(key).store("throttle").max_concurrent(20)
}

/// How long Redis keeps the key, in milliseconds.
#[allow(clippy::unwrap_used)]
async fn ttl(store: &Store, key: &str) -> i64 {
    let driver = store.driver::<RedisDriver>().unwrap();
    let mut client = driver.client().await.unwrap();

    client.pttl(driver.key(key)).await.unwrap()
}

#[allow(clippy::unwrap_used)]
async fn exists(store: &Store, key: &str) -> bool {
    let driver = store.driver::<RedisDriver>().unwrap();
    let mut client = driver.client().await.unwrap();

    client.exists(driver.key(key)).await.unwrap()
}

/// How many of `amount` calls at once, spread among the servers, start within `time`.
#[allow(clippy::unwrap_used)]
async fn passed(servers: &[Throttle], amount: usize, time: Duration) -> usize {
    let mut calls = Vec::new();

    for call in 0..amount {
        let server = servers[call % servers.len()].clone();

        calls.push(tokio::spawn(async move {
            Timeout::when(server.schedule(|_| async { Ok(()) }))
                .after(time)
                .race()
                .await
                .is_ok()
        }));
    }

    let mut passed = 0;

    for call in calls {
        passed += usize::from(call.await.unwrap());
    }

    passed
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_servers_never_pass_a_rule_together() {
    redis();

    let servers: Vec<_> = (0..3)
        .map(|_| server("example_api").add_rule(Rule::per_minute(7)))
        .collect();

    assert_eq!(passed(&servers, 30, 1500.milliseconds()).await, 7);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_servers_share_the_targets() {
    redis();

    let servers: Vec<_> = (0..3)
        .map(|_| {
            server("example_api")
                .add_rule(Rule::per_minute(3))
                .add_target(Target::new("first"))
                .add_target(Target::new("second"))
                .target_selection_strategy(Selection::RoundRobin)
        })
        .collect();

    assert_eq!(passed(&servers, 20, 1500.milliseconds()).await, 6);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_cooldown_reaches_the_other_servers() {
    redis();

    let first = server("example_api")
        .add_rule(Rule::per_second(10))
        .retry_strategy(|_| Decision::fail().cooldown(300.milliseconds()));
    let second = server("example_api").add_rule(Rule::per_second(10));
    let failed = first
        .schedule(|_| async { Err::<(), _>(Exception::new("429")) })
        .await;
    let started = Instant::now();

    second.schedule(|_| async { Ok(()) }).await.unwrap();

    assert!(failed.is_err());
    assert!(started.elapsed() >= 250.milliseconds());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_counters_live_as_long_as_their_last_window() {
    let store = redis();
    let throttle = server("example_api")
        .add_rule(Rule::per_second(1))
        .add_rule(Rule::per_minute(10));

    throttle.schedule(|_| async { Ok(()) }).await.unwrap();

    assert!((59_000..=60_100).contains(&ttl(&store, "example_api").await));
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_cooldown_longer_than_the_windows_keeps_the_counters() {
    let store = redis();
    let throttle = server("example_api")
        .add_rule(Rule::per_second(10))
        .retry_strategy(|_| Decision::fail().cooldown(2.minutes()));

    throttle
        .schedule(|_| async { Err::<(), _>(Exception::new("429")) })
        .await
        .unwrap_err();

    assert!(ttl(&store, "example_api").await >= 119_000);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_reset_after_the_window_keeps_the_counters() {
    let store = redis();
    let throttle = server("example_api").add_rule(Rule::per_month(200_000));
    let target = throttle.get_target(Target::new("main")).unwrap();

    target
        .sync_state(Window::Month, 0)
        .reset_in(31.days())
        .await
        .unwrap();

    assert!(ttl(&store, "example_api:main").await >= 31 * 86_400_000 - 1_000);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn each_change_releases_its_lock() {
    let store = redis();
    let throttle = server("example_api").add_rule(Rule::per_second(10));

    throttle.schedule(|_| async { Ok(()) }).await.unwrap();

    assert!(exists(&store, "example_api").await);
    assert!(!exists(&store, "lock:throttle:example_api").await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::unwrap_used)]
async fn calls_dropped_in_the_middle_do_not_leave_the_lock_behind() {
    let store = redis();
    let throttle = server("example_api").add_rule(Rule::per_second(1_000));

    // Each call is dropped at a different moment of its change.
    for micros in (0..2_000).step_by(50) {
        let call = throttle.schedule(|_| async { Ok(()) });
        let _ = Timeout::when(call)
            .after(Duration::from_micros(micros))
            .race()
            .await;
    }

    let started = Instant::now();

    throttle.schedule(|_| async { Ok(()) }).await.unwrap();

    // It may wait for the changes of the dropped calls, which still run. A lock left behind
    // would hold it for 15 seconds.
    assert!(started.elapsed() < 5.seconds());

    // The changes of the dropped calls end by themselves, far before the lock would expire.
    let started = Instant::now();

    while exists(&store, "lock:throttle:example_api").await {
        assert!(started.elapsed() < 5.seconds(), "a lock was left behind");
        sleep(20.milliseconds()).await;
    }
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn truncate_deletes_only_the_keys_of_the_throttle() {
    let store = redis();
    let throttle = server("example_api")
        .add_rule(Rule::per_minute(1))
        .add_target(Target::new("first"));

    store.set("users:1:name", "Ana").await.unwrap();
    throttle.schedule(|_| async { Ok(()) }).await.unwrap();

    assert!(exists(&store, "example_api:first").await);

    throttle.truncate().await.unwrap();

    assert!(!exists(&store, "example_api:first").await);
    assert!(exists(&store, "users:1:name").await);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_store_that_does_not_answer_fails_the_call_at_once() {
    // Nothing listens in the port 1.
    Config::set(
        "cache.stores.throttle",
        StoreConfig::redis("redis://127.0.0.1:1".into()),
    )
    .unwrap();

    let started = Instant::now();
    let error = server("example_api")
        .add_rule(Rule::per_second(1))
        .schedule(|_| async { Ok(()) })
        .await
        .unwrap_err();

    assert_eq!(error.code, "E_REDIS_ERROR");
    assert!(started.elapsed() < 4.seconds());
}
