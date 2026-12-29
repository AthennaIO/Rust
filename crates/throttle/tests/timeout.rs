//! The timeout: the most a call waits before its function runs.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use athenna_cache::Cache;
use athenna_common::prelude::*;
use athenna_config::Config;
use athenna_throttle::prelude::*;
use tokio::sync::Semaphore;

fn key() -> String {
    format!("test:{}", Uuid::new_v4())
}

/// How many calls the counters of the key have, in the window of a minute.
#[allow(clippy::unwrap_used)]
async fn counted(key: &str) -> u64 {
    let state: serde_json::Value = Cache::get(key).await.unwrap().unwrap_or_default();

    state["buckets"]["minute"]
        .as_array()
        .map(|entries| entries.iter().filter_map(|entry| entry[1].as_u64()).sum())
        .unwrap_or(0)
}

fn code(result: Result<(), Exception>) -> Option<String> {
    result.err().map(|error| error.code.clone())
}

#[test]
fn the_timeout_of_the_config_is_5_minutes() {
    assert_eq!(Config::get::<ThrottleConfig>().timeout, 5.minutes());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_call_that_would_wait_longer_fails_at_once_without_counting() {
    let key = key();
    let throttle = Throttle::build(key.clone())
        .add_rule(Rule::per_minute(1))
        .timeout(500.milliseconds());

    throttle.schedule(async |_| Ok(())).await.unwrap();

    let started = Instant::now();
    let result = throttle.schedule(async |_| Ok(())).await;

    assert_eq!(code(result).as_deref(), Some("E_THROTTLE_TIMEOUT_ERROR"));
    assert!(
        started.elapsed() < 250.milliseconds(),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(counted(&key).await, 1);
    assert_eq!(throttle.get_queued_count(), 0);
    assert_eq!(throttle.get_active_count(), 0);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_timeout_error_says_the_key_of_the_throttle() {
    let throttle = Throttle::build("example_api")
        .add_rule(Rule::per_minute(1))
        .add_target(Target::new("first"))
        .timeout(100.milliseconds());

    throttle.truncate().await.unwrap();
    throttle.schedule(async |_| Ok(())).await.unwrap();

    let error = throttle.schedule(async |_| Ok(())).await.unwrap_err();

    assert_eq!(error.status, 504);
    assert_eq!(
        error.message,
        "the call of the throttle `example_api` would wait longer than its timeout"
    );
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_wait_shorter_than_the_timeout_passes() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds())
        .timeout(1.seconds());

    throttle.schedule(async |_| Ok(())).await.unwrap();
    throttle.schedule(async |_| Ok(())).await.unwrap();
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_timeout_of_the_config_is_used_without_one_in_the_throttle() {
    Config::set("throttle.timeout", 100.milliseconds()).unwrap();

    let throttle = Throttle::build(key()).add_rule(Rule::per_minute(1));

    throttle.schedule(async |_| Ok(())).await.unwrap();

    let result = throttle.schedule(async |_| Ok(())).await;

    assert_eq!(code(result).as_deref(), Some("E_THROTTLE_TIMEOUT_ERROR"));
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_timeout_of_the_throttle_wins_over_the_config() {
    Config::set("throttle.timeout", 100.milliseconds()).unwrap();

    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 300.milliseconds())
        .timeout(1.seconds());

    throttle.schedule(async |_| Ok(())).await.unwrap();
    throttle.schedule(async |_| Ok(())).await.unwrap();
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_timeout_covers_the_turn_in_the_queue() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(100))
        .timeout(200.milliseconds());
    let gate = Arc::new(Semaphore::new(0));
    let first = {
        let (throttle, gate) = (throttle.clone(), Arc::clone(&gate));

        tokio::spawn(async move {
            throttle
                .schedule(async |_| {
                    let _pass = gate.acquire().await;

                    Ok(())
                })
                .await
        })
    };

    while throttle.get_active_count() == 0 {
        sleep(5.milliseconds()).await;
    }

    let started = Instant::now();
    let result = throttle.schedule(async |_| Ok(())).await;

    assert_eq!(code(result).as_deref(), Some("E_THROTTLE_TIMEOUT_ERROR"));
    assert!(
        started.elapsed() >= 190.milliseconds(),
        "{:?}",
        started.elapsed()
    );
    assert!(started.elapsed() < 2.seconds());
    assert_eq!(throttle.get_queued_count(), 0);

    gate.add_permits(1);
    first.await.unwrap().unwrap();
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_timeout_covers_the_lock_of_the_counters() {
    let key = key();
    let held = Cache::store("default")
        .unwrap()
        .lock(&format!("throttle:{key}"), 10.seconds());

    assert!(held.acquire().await.unwrap());

    let throttle = Throttle::build(key.clone())
        .add_rule(Rule::per_second(10))
        .timeout(200.milliseconds());
    let started = Instant::now();
    let result = throttle.schedule(async |_| Ok(())).await;

    assert_eq!(code(result).as_deref(), Some("E_THROTTLE_TIMEOUT_ERROR"));
    assert!(started.elapsed() < 2.seconds(), "{:?}", started.elapsed());

    held.release().await.unwrap();
    throttle.schedule(async |_| Ok(())).await.unwrap();
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn each_attempt_has_a_timeout_of_its_own() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 200.milliseconds())
        .timeout(300.milliseconds())
        .retry_strategy(|_| Decision::retry_same());
    let attempts = AtomicUsize::new(0);

    throttle.schedule(async |_| Ok(())).await.unwrap();

    let started = Instant::now();

    // Each attempt waits about 200 ms: more than the timeout together, less alone.
    throttle
        .schedule(async |_| match attempts.fetch_add(1, Ordering::SeqCst) {
            0 => Err(Exception::new("busy")),
            _ => Ok(()),
        })
        .await
        .unwrap();

    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert!(
        started.elapsed() >= 350.milliseconds(),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_retry_that_cannot_run_in_time_returns_the_error_of_the_function() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(10))
        .timeout(200.milliseconds())
        .retry_strategy(|_| Decision::retry_same().cooldown(1.minutes()));
    let attempts = AtomicUsize::new(0);
    let started = Instant::now();
    let error = throttle
        .schedule(async |_| {
            attempts.fetch_add(1, Ordering::SeqCst);

            Err::<(), _>(Exception::new("the API answered 429").status(429))
        })
        .await
        .err();

    assert_eq!(error.map(|error| error.status), Some(429));
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert!(
        started.elapsed() < 150.milliseconds(),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_call_that_timed_out_does_not_hold_the_next_one() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 300.milliseconds())
        .timeout(100.milliseconds());

    throttle.schedule(async |_| Ok(())).await.unwrap();

    assert!(throttle.schedule(async |_| Ok(())).await.is_err());

    sleep(300.milliseconds()).await;

    let started = Instant::now();

    throttle.schedule(async |_| Ok(())).await.unwrap();

    assert!(
        started.elapsed() < 100.milliseconds(),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_timeout_of_duration_max_waits_as_long_as_the_rules_need() {
    Config::set("throttle.timeout", 100.milliseconds()).unwrap();

    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 300.milliseconds())
        .timeout(Duration::MAX);

    throttle.schedule(async |_| Ok(())).await.unwrap();

    let started = Instant::now();

    throttle.schedule(async |_| Ok(())).await.unwrap();

    assert!(
        started.elapsed() >= 250.milliseconds(),
        "{:?}",
        started.elapsed()
    );
}
