//! The queue of a throttle: the counts, `truncate()`, the waits and the cancel.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use athenna_cache::Cache;
use athenna_common::prelude::*;
use athenna_throttle::PendingContext;
use athenna_throttle::prelude::*;
use tokio::sync::Semaphore;

fn key() -> String {
    format!("test:{}", Uuid::new_v4())
}

/// A gate that the functions wait for, until the test opens it.
fn gate() -> Arc<Semaphore> {
    Arc::new(Semaphore::new(0))
}

fn open(gate: &Semaphore) {
    gate.add_permits(Semaphore::MAX_PERMITS / 2);
}

/// Start a call that waits at the gate, and returns `value`.
fn call(
    throttle: &Throttle,
    gate: &Arc<Semaphore>,
    value: &'static str,
) -> tokio::task::JoinHandle<Result<&'static str, Exception>> {
    let throttle = throttle.clone();
    let gate = Arc::clone(gate);

    tokio::spawn(async move {
        throttle
            .schedule(|_| {
                let gate = Arc::clone(&gate);

                async move {
                    let _pass = gate.acquire().await;

                    Ok(value)
                }
            })
            .await
    })
}

/// Wait until the condition is true, for one second at most.
async fn until(condition: impl Fn() -> bool) {
    let started = Instant::now();

    while !condition() {
        assert!(
            started.elapsed() < 1.seconds(),
            "the condition never came true"
        );
        sleep(5.milliseconds()).await;
    }
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn truncate_deletes_only_the_counters_of_the_throttle() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_minute(1))
        .add_target(Target::new("first"));
    let store = Cache::store("default").unwrap();

    store.set("users:1:name", "Ana").await.unwrap();
    throttle.schedule(|_| async { Ok(()) }).await.unwrap();
    throttle.truncate().await.unwrap();

    // The next call does not wait a minute.
    let started = Instant::now();

    throttle.schedule(|_| async { Ok(()) }).await.unwrap();

    assert!(started.elapsed() < 1.seconds());
    assert_eq!(
        store
            .get::<String>("users:1:name")
            .await
            .unwrap()
            .as_deref(),
        Some("Ana")
    );
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_queued_count_has_the_calls_that_wait() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds());
    let gate = gate();
    let calls: Vec<_> = ["ok0", "ok1", "ok2", "ok3", "ok4"]
        .into_iter()
        .map(|value| call(&throttle, &gate, value))
        .collect();

    until(|| throttle.get_active_count() == 1).await;

    assert_eq!(throttle.get_queued_count(), 4);

    open(&gate);

    for call in calls {
        call.await.unwrap().unwrap();
    }

    assert_eq!(throttle.get_queued_count(), 0);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_active_count_has_the_calls_that_run() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds());
    let gate = gate();
    let values = ["ok0", "ok1", "ok2", "ok3", "ok4"];
    let calls: Vec<_> = values
        .into_iter()
        .map(|value| call(&throttle, &gate, value))
        .collect();

    sleep(500.milliseconds()).await;

    // One at a time, by default.
    assert_eq!(throttle.get_active_count(), 1);

    open(&gate);

    let mut responses = Vec::new();

    for call in calls {
        responses.push(call.await.unwrap().unwrap());
    }

    assert_eq!(responses, values);
    assert_eq!(throttle.get_active_count(), 0);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_active_count_respects_max_concurrent() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds())
        .max_concurrent(5);
    let gate = gate();
    let values = ["ok0", "ok1", "ok2", "ok3", "ok4", "ok5", "ok6", "ok7"];
    let calls: Vec<_> = values
        .into_iter()
        .map(|value| call(&throttle, &gate, value))
        .collect();

    sleep(600.milliseconds()).await;

    assert_eq!(throttle.get_active_count(), 5);
    assert_eq!(throttle.get_queued_count(), 3);

    open(&gate);

    let mut responses = Vec::new();

    for call in calls {
        responses.push(call.await.unwrap().unwrap());
    }

    assert_eq!(responses, values);
    assert_eq!(throttle.get_active_count(), 0);
}

#[tokio::test]
async fn available_in_says_when_a_waiting_call_tries_again() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds())
        .max_concurrent(10);
    let gate = gate();
    let _forever = call(&throttle, &gate, "never");
    let _waits = {
        let throttle = throttle.clone();

        tokio::spawn(async move { throttle.schedule(|_| async { Ok(()) }).await })
    };

    until(|| !throttle.get_available_in().is_zero()).await;

    let available_in = throttle.get_available_in();

    // At most the window, which the call waits for: the poll above may come late.
    assert!(available_in <= 101.milliseconds(), "{available_in:?}");

    until(|| throttle.get_available_in().is_zero()).await;
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_waiting_call_that_is_dropped_leaves_the_queue() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds());
    let gate = gate();
    let first = call(&throttle, &gate, "ok0");
    let dropped = call(&throttle, &gate, "ok1");
    let last = call(&throttle, &gate, "ok2");

    until(|| throttle.get_queued_count() == 2).await;

    dropped.abort();
    sleep(30.milliseconds()).await;

    assert_eq!(throttle.get_queued_count(), 1);

    open(&gate);

    assert_eq!(first.await.unwrap().unwrap(), "ok0");
    assert_eq!(last.await.unwrap().unwrap(), "ok2");
    assert!(dropped.await.unwrap_err().is_cancelled());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_running_call_that_is_dropped_stops_at_its_next_await() {
    let throttle = Throttle::build(key()).add_rule(Rule::per_second(1));
    let started = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let call = {
        let throttle = throttle.clone();
        let (started, finished) = (Arc::clone(&started), Arc::clone(&finished));

        tokio::spawn(async move {
            throttle
                .schedule(|_| {
                    let (started, finished) = (Arc::clone(&started), Arc::clone(&finished));

                    async move {
                        started.store(true, Ordering::SeqCst);
                        sleep(1.seconds()).await;
                        finished.store(true, Ordering::SeqCst);

                        Ok(())
                    }
                })
                .await
        })
    };

    until(|| started.load(Ordering::SeqCst)).await;
    call.abort();

    assert!(call.await.unwrap_err().is_cancelled());
    assert!(!finished.load(Ordering::SeqCst));
    assert_eq!(throttle.get_active_count(), 0);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_call_that_is_never_awaited_does_nothing() {
    let throttle = Throttle::build(key()).add_rule(Rule::per_second(5));
    let ran = Arc::new(AtomicBool::new(false));
    let call = throttle.schedule(|_| {
        let ran = Arc::clone(&ran);

        async move {
            ran.store(true, Ordering::SeqCst);

            Ok(())
        }
    });

    drop(call);

    let remaining = throttle
        .schedule(async |target| Ok(target.get_remaining(Window::Second).await?))
        .await
        .unwrap();

    assert!(!ran.load(Ordering::SeqCst));
    // Only the call that read it.
    assert_eq!(remaining, 4);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_call_that_ends_before_its_timeout_returns_its_value() {
    let throttle = Throttle::build(key()).add_rule(Rule::per_second(1));
    let value = Timeout::when(throttle.schedule(|_| async { Ok("ok") }))
        .after(1.seconds())
        .race()
        .await
        .unwrap();

    assert_eq!(value, "ok");
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_dropped_call_does_not_stall_the_next_one() {
    let throttle = Throttle::build(key()).add_rule(Rule::per_second(1));

    throttle.schedule(|_| async { Ok(()) }).await.unwrap();

    // It waits for the rule and holds the turn, until the timeout drops it.
    let dropped = Timeout::when(throttle.schedule(|_| async { Ok(()) }))
        .after(100.milliseconds())
        .race()
        .await;

    assert!(dropped.is_err());
    assert_eq!(throttle.get_queued_count(), 0);
    assert_eq!(throttle.get_active_count(), 0);

    let started = Instant::now();

    throttle.schedule(|_| async { Ok(()) }).await.unwrap();

    // It only waits for the rule of the first call, about 900 ms. A lock left behind would
    // hold it for 15 seconds.
    assert!(started.elapsed() < 2.seconds());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn on_pending_says_why_a_call_waits() {
    let seen: Arc<Mutex<Vec<PendingContext>>> = Arc::default();
    let throttle = {
        let seen = Arc::clone(&seen);

        Throttle::build(key())
            .add_rule(Rule::per_second(1))
            .window(Window::Second, 100.milliseconds())
            .on_pending(move |pending| seen.lock().unwrap().push(pending.clone()))
    };
    let gate = gate();
    let first = call(&throttle, &gate, "ok0");
    let second = call(&throttle, &gate, "ok1");

    until(|| !seen.lock().unwrap().is_empty()).await;
    open(&gate);
    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();

    let seen = seen.lock().unwrap();
    let reasons: Vec<Reason> = seen.iter().map(|pending| pending.reason).collect();

    // The second call waits for the first, and then for the rule.
    assert_eq!(reasons[0], Reason::Concurrency);
    assert!(reasons.contains(&Reason::RateLimit));

    let rate_limit = seen
        .iter()
        .find(|pending| pending.reason == Reason::RateLimit)
        .unwrap();

    assert!(rate_limit.delay > 0.milliseconds() && rate_limit.delay <= 100.milliseconds());
    assert_eq!(rate_limit.attempt, 1);
    assert_eq!(rate_limit.target_id, None);
}
