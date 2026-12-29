//! The rules: how long the calls wait, and what a throttle needs.

use std::time::{Duration, Instant};

use athenna_common::prelude::*;
use athenna_throttle::prelude::*;

/// A key that no other test uses.
fn key() -> String {
    format!("test:{}", Uuid::new_v4())
}

/// Run `amount` calls at once, and return when each function started, in order.
#[allow(clippy::unwrap_used)]
async fn starts<M: Send + Sync + 'static>(throttle: &Throttle<M>, amount: usize) -> Vec<Instant> {
    let mut calls = Vec::new();

    for _ in 0..amount {
        let throttle = throttle.clone();

        calls.push(tokio::spawn(async move {
            throttle.schedule(|_| async { Ok(Instant::now()) }).await
        }));
    }

    let mut starts = Vec::new();

    for call in calls {
        starts.push(call.await.unwrap().unwrap());
    }

    starts.sort();
    starts
}

/// How many of `amount` calls at once start within `time`. The rest wait for the window.
#[allow(clippy::unwrap_used)]
async fn passed<M: Send + Sync + 'static>(
    throttles: &[Throttle<M>],
    amount: usize,
    time: Duration,
) -> usize {
    let mut calls = Vec::new();

    for call in 0..amount {
        let throttle = throttles[call % throttles.len()].clone();

        calls.push(tokio::spawn(async move {
            Timeout::when(throttle.schedule(|_| async { Ok(()) }))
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

#[tokio::test]
async fn without_a_store_the_default_store_of_the_cache_keeps_the_counters() {
    let result = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .schedule(|_| async { Ok("ok") })
        .await;

    assert_eq!(result.ok(), Some("ok"));
}

#[tokio::test]
async fn a_throttle_without_rules_fails() {
    let error = Throttle::build("example_api")
        .schedule(|_| async { Ok(()) })
        .await
        .err()
        .map(|error| error.code.clone());

    assert_eq!(error.as_deref(), Some("E_MISSING_RULE_ERROR"));
}

#[tokio::test]
async fn one_call_per_second_spreads_the_calls() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds());
    let starts = starts(&throttle, 5).await;

    assert!(starts[4] - starts[0] >= 400.milliseconds());
}

#[tokio::test]
async fn set_rules_adds_many_rules() {
    let throttle = Throttle::build(key())
        .set_rules([Rule::per_second(1)])
        .window(Window::Second, 100.milliseconds());
    let starts = starts(&throttle, 5).await;

    assert!(starts[4] - starts[0] >= 400.milliseconds());
}

#[tokio::test]
async fn the_error_of_the_function_is_returned() {
    let error = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .schedule(|_| async { Err::<(), _>(Exception::new("failed")) })
        .await
        .err()
        .map(|error| error.message.clone());

    assert_eq!(error.as_deref(), Some("failed"));
}

async fn assert_one_call_per(window: Window, rule: Rule) {
    let throttle = Throttle::build(key())
        .add_rule(rule)
        .window(window, 100.milliseconds());
    let starts = starts(&throttle, 5).await;

    assert!(starts[4] - starts[0] >= 400.milliseconds(), "{window}");
}

#[tokio::test]
async fn one_call_per_minute_spreads_the_calls() {
    assert_one_call_per(Window::Minute, Rule::per_minute(1)).await;
}

#[tokio::test]
async fn one_call_per_hour_spreads_the_calls() {
    assert_one_call_per(Window::Hour, Rule::per_hour(1)).await;
}

#[tokio::test]
async fn one_call_per_day_spreads_the_calls() {
    assert_one_call_per(Window::Day, Rule::per_day(1)).await;
}

#[tokio::test]
async fn one_call_per_month_spreads_the_calls() {
    assert_one_call_per(Window::Month, Rule::per_month(1)).await;
}

#[tokio::test]
async fn a_call_waits_for_every_rule() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .add_rule(Rule::per_minute(2))
        .window(Window::Second, 300.milliseconds())
        .window(Window::Minute, 400.milliseconds());
    let starts = starts(&throttle, 6).await;
    let gap = |call: usize| starts[call] - starts[call - 1];

    // One call each 300 ms, and only two in any 400 ms.
    assert!(gap(1) >= 200.milliseconds());
    assert!(gap(2) >= 299.milliseconds());
    assert!(gap(3) >= 199.milliseconds());
    assert!(gap(4) >= 299.milliseconds());
    assert!(gap(5) >= 199.milliseconds());
    assert!(starts[5] - starts[0] >= 799.milliseconds());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_window_that_was_not_changed_keeps_its_size() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_minute(5))
        .window(Window::Second, 100.milliseconds());

    starts(&throttle, 2).await;

    let remaining = throttle
        .schedule(async |target| Ok(target.get_remaining(Window::Minute).await?))
        .await
        .unwrap();

    // Two calls before, and this one.
    assert_eq!(remaining, 2);
}

#[tokio::test]
async fn many_calls_at_once_pass_exactly_the_limit() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_minute(7))
        .max_concurrent(20);

    assert_eq!(passed(&[throttle], 20, 1.seconds()).await, 7);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn throttles_with_the_same_key_never_pass_a_rule_together() {
    let key = key();
    let throttles: Vec<_> = (0..3)
        .map(|_| {
            Throttle::build(key.clone())
                .add_rule(Rule::per_minute(5))
                .max_concurrent(10)
        })
        .collect();

    assert_eq!(passed(&throttles, 30, 1.seconds()).await, 5);
}
