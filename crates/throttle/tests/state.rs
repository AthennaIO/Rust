//! The counters of a target: read them, copy the headers of an API into them, and what
//! the store keeps.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use athenna_cache::Cache;
use athenna_common::prelude::*;
use athenna_throttle::prelude::*;

fn key() -> String {
    format!("test:{}", Uuid::new_v4())
}

/// How far the time is from now: positive in the future.
fn from_now(time: SystemTime) -> i128 {
    match time.duration_since(SystemTime::now()) {
        Ok(ahead) => ahead.as_millis() as i128,
        Err(behind) => -(behind.duration().as_millis() as i128),
    }
}

/// Run `amount` calls at once and count them.
#[allow(clippy::unwrap_used)]
async fn run(throttle: &Throttle, amount: usize) -> usize {
    let count = Arc::new(AtomicUsize::new(0));
    let mut calls = Vec::new();

    for _ in 0..amount {
        let (throttle, count) = (throttle.clone(), Arc::clone(&count));

        calls.push(tokio::spawn(async move {
            throttle
                .schedule(|_| {
                    let count = Arc::clone(&count);

                    async move {
                        count.fetch_add(1, Ordering::SeqCst);

                        Ok(())
                    }
                })
                .await
        }));
    }

    for call in calls {
        call.await.unwrap().unwrap();
    }

    count.load(Ordering::SeqCst)
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn update_remaining_in_a_call_holds_the_next_calls() {
    let throttle = Throttle::build(key()).add_rule(Rule::per_second(10));
    let started = Instant::now();

    throttle
        .schedule(async |target| Ok(target.update_remaining(Window::Second, 2).await?))
        .await
        .unwrap();

    // Two calls fit, and the third waits for the window.
    assert_eq!(run(&throttle, 3).await, 3);
    assert!(started.elapsed() >= 800.milliseconds());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn update_remaining_in_a_call_with_targets_holds_the_next_calls() {
    let throttle = Throttle::build(key())
        .window(Window::Minute, 500.milliseconds())
        .add_target(Target::new("api0").add_rule(Rule::per_minute(10)));
    let started = Instant::now();

    throttle
        .schedule(async |target| Ok(target.update_remaining(Window::Minute, 3).await?))
        .await
        .unwrap();

    assert_eq!(run(&throttle, 4).await, 4);
    assert!(started.elapsed() >= 400.milliseconds());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn no_calls_remaining_hold_the_next_call() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(5))
        .window(Window::Second, 200.milliseconds());
    let started = Instant::now();

    throttle
        .schedule(async |target| Ok(target.update_remaining(Window::Second, 0).await?))
        .await
        .unwrap();
    run(&throttle, 1).await;

    assert!(started.elapsed() >= 150.milliseconds());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn each_window_has_its_own_remaining() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(5))
        .add_rule(Rule::per_minute(10))
        .window(Window::Second, 100.milliseconds())
        .window(Window::Minute, 200.milliseconds());

    throttle
        .schedule(|target| async move {
            target.update_remaining(Window::Second, 2).await?;
            target.update_remaining(Window::Minute, 5).await?;

            assert_eq!(target.get_remaining(Window::Second).await?, 2);
            assert_eq!(target.get_remaining(Window::Minute).await?, 5);

            Ok(())
        })
        .await
        .unwrap();

    assert_eq!(run(&throttle, 2).await, 2);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn get_remaining_counts_the_calls() {
    let throttle = Throttle::build(key()).add_rule(Rule::per_second(5));
    let read =
        || throttle.schedule(async |target| Ok(target.get_remaining(Window::Second).await?));

    assert_eq!(read().await.unwrap(), 4);
    assert_eq!(read().await.unwrap(), 3);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn each_window_counts_the_calls() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(5))
        .add_rule(Rule::per_minute(10));
    let (second, minute) = throttle
        .schedule(|target| async move {
            Ok((
                target.get_remaining(Window::Second).await?,
                target.get_remaining(Window::Minute).await?,
            ))
        })
        .await
        .unwrap();

    assert_eq!((second, minute), (4, 9));
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn get_reset_at_is_when_the_oldest_call_leaves() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(5))
        .window(Window::Second, 100.milliseconds());
    let reset_at = throttle
        .schedule(async |target| Ok(target.get_reset_at(Window::Second).await?))
        .await
        .unwrap();

    assert!((0..=150).contains(&from_now(reset_at)));
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_window_without_calls_resets_now() {
    let throttle = Throttle::build(key()).add_rule(Rule::per_second(5));
    let target = throttle.get_target(Target::new("main")).unwrap();

    assert!(from_now(target.get_reset_at(Window::Second).await.unwrap()) <= 0);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn update_reset_at_moves_the_reset() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(2))
        .window(Window::Second, 500.milliseconds());

    throttle
        .schedule(async |target| Ok(target.update_reset_at(Window::Second, 1.seconds()).await?))
        .await
        .unwrap();

    let reset_at = throttle
        .schedule(async |target| Ok(target.get_reset_at(Window::Second).await?))
        .await
        .unwrap();

    assert!(
        (900..=1_100).contains(&from_now(reset_at)),
        "{}",
        from_now(reset_at)
    );
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn update_remaining_keeps_the_reset() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(10))
        .window(Window::Second, 500.milliseconds());
    let (before, after, remaining) = throttle
        .schedule(|target| async move {
            target.update_reset_at(Window::Second, 1.seconds()).await?;

            let before = target.get_reset_at(Window::Second).await?;

            target.update_remaining(Window::Second, 3).await?;

            Ok((
                before,
                target.get_reset_at(Window::Second).await?,
                target.get_remaining(Window::Second).await?,
            ))
        })
        .await
        .unwrap();

    assert_eq!(remaining, 3);
    assert_eq!(after, before);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn sync_state_sets_the_remaining_and_the_reset_at_once() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(10))
        .window(Window::Second, 500.milliseconds());
    let (remaining, reset_at) = throttle
        .schedule(|target| async move {
            target
                .sync_state(Window::Second, 3)
                .reset_in(1.seconds())
                .await?;

            Ok((
                target.get_remaining(Window::Second).await?,
                target.get_reset_at(Window::Second).await?,
            ))
        })
        .await
        .unwrap();

    assert_eq!(remaining, 3);
    assert!((900..=1_100).contains(&from_now(reset_at)));
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_call_may_compare_the_remaining_before_updating_it() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_minute(10))
        .window(Window::Minute, 1.seconds());
    let updates = Arc::new(AtomicUsize::new(0));

    for _ in 0..2 {
        let updates = Arc::clone(&updates);

        throttle
            .schedule(|target| {
                let updates = Arc::clone(&updates);

                async move {
                    // The API says 5 are left.
                    if target.get_remaining(Window::Minute).await? != 5 {
                        target.update_remaining(Window::Minute, 5).await?;
                        updates.fetch_add(1, Ordering::SeqCst);
                    }

                    Ok(())
                }
            })
            .await
            .unwrap();
    }

    let remaining = throttle
        .schedule(async |target| Ok(target.get_remaining(Window::Minute).await?))
        .await
        .unwrap();

    assert_eq!(updates.load(Ordering::SeqCst), 2);
    assert_eq!(remaining, 4);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_call_may_compare_the_reset_before_updating_it() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_month(100))
        .window(Window::Month, 1.seconds());
    let updated = throttle
        .schedule(|target| async move {
            // The API says it resets in 5 seconds.
            let ours = from_now(target.get_reset_at(Window::Month).await?);

            if (5_000 - ours).abs() > 100 {
                target.update_reset_at(Window::Month, 5.seconds()).await?;

                return Ok(true);
            }

            Ok(false)
        })
        .await
        .unwrap();

    assert!(updated);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_target_reads_its_own_counters() {
    let throttle =
        Throttle::build(key()).add_target(Target::new("api0").add_rule(Rule::per_minute(10)));
    let (remaining, reset_at) = throttle
        .schedule(|target| async move {
            Ok((
                target.get_remaining(Window::Minute).await?,
                target.get_reset_at(Window::Minute).await?,
            ))
        })
        .await
        .unwrap();

    assert_eq!(remaining, 9);
    assert!(reset_at >= SystemTime::now());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_target_of_get_target_shares_the_counters_of_the_calls() {
    let throttle = Throttle::build(key()).add_rule(Rule::per_month(200_000));
    let target = throttle.get_target(Target::new("main")).unwrap();
    let main = throttle.clone().add_target(Target::new("main"));

    main.schedule(|_| async { Ok(()) }).await.unwrap();

    assert_eq!(target.get_remaining(Window::Month).await.unwrap(), 199_999);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_calls_of_one_slot_share_one_entry_in_the_store() {
    let key = key();
    let throttle = Throttle::build(key.clone()).add_rule(Rule::per_hour(1_000_000));

    for _ in 0..200 {
        throttle.schedule(|_| async { Ok(()) }).await.unwrap();
    }

    let state: serde_json::Value = Cache::get(&key).await.unwrap().unwrap();
    let entries = state["buckets"]["hour"].as_array().unwrap();
    let used: u64 = entries.iter().map(|entry| entry[1].as_u64().unwrap()).sum();

    assert_eq!(used, 200);
    assert!(entries.len() <= 2);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn sync_state_keeps_one_small_entry() {
    let key = key();
    let throttle = Throttle::build(key.clone()).add_rule(Rule::per_month(1_500_000));
    let target = throttle.get_target(Target::new("main")).unwrap();

    target
        .sync_state(Window::Month, 0)
        .reset_in(1.days())
        .await
        .unwrap();

    let stored: serde_json::Value = Cache::get(&format!("{key}:main")).await.unwrap().unwrap();

    assert!(stored.to_string().len() < 100);
    assert_eq!(target.get_remaining(Window::Month).await.unwrap(), 0);
    assert!(
        (86_395_000..=86_400_000)
            .contains(&from_now(target.get_reset_at(Window::Month).await.unwrap()))
    );
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_sync_after_the_end_of_the_window_keeps_its_counters() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(5))
        .window(Window::Second, 100.milliseconds());
    let target = throttle.get_target(Target::new("main")).unwrap();

    target
        .sync_state(Window::Second, 0)
        .reset_in(500.milliseconds())
        .await
        .unwrap();
    sleep(250.milliseconds()).await;

    assert_eq!(target.get_remaining(Window::Second).await.unwrap(), 0);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_value_that_is_not_a_state_counts_as_no_calls() {
    let values = [
        serde_json::json!({ "0": [], "length": 2 }),
        serde_json::json!([null, null]),
        serde_json::json!([1_800_000_000_000_u64]),
        serde_json::json!(42),
        serde_json::json!({ "buckets": { "minute": [[1_800_000_000_000_u64, 1], null] } }),
        serde_json::json!("text"),
    ];

    for value in values {
        let key = key();

        Cache::set(&key, &value).await.unwrap();

        let throttle = Throttle::build(key)
            .add_rule(Rule::per_minute(5))
            .add_rule(Rule::per_hour(10));
        let remaining = throttle
            .schedule(async |target| Ok(target.get_remaining(Window::Minute).await?))
            .await
            .unwrap();

        assert_eq!(remaining, 4, "{value}");
    }
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_read_never_writes() {
    let key = key();
    let throttle = Throttle::build(key.clone()).add_rule(Rule::per_minute(5));
    let target = throttle.get_target(Target::new("main")).unwrap();

    target.get_remaining(Window::Minute).await.unwrap();
    target.get_reset_at(Window::Minute).await.unwrap();

    assert!(!Cache::has(&format!("{key}:main")).await.unwrap());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_window_without_a_rule_fails() {
    let throttle = Throttle::build("example_api").add_rule(Rule::per_minute(5));
    let target = throttle.get_target(Target::new("main")).unwrap();
    let error = target.get_remaining(Window::Hour).await.unwrap_err();

    assert_eq!(
        error,
        ThrottleError::WindowNotFound {
            key: "example_api:main".into(),
            window: Window::Hour,
        }
    );
    assert_eq!(
        error.to_string(),
        "the target `example_api:main` has no rule per hour"
    );
}

#[tokio::test]
async fn a_target_that_no_throttle_gave_has_no_counters() {
    let error = Target::new("main")
        .get_remaining(Window::Minute)
        .await
        .err();

    assert_eq!(error, Some(ThrottleError::NotBound { id: "main".into() }));
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_reset_more_than_365_days_ahead_fails() {
    let throttle = Throttle::build("example_api").add_rule(Rule::per_month(5));
    let target = throttle.get_target(Target::new("main")).unwrap();
    // A date in seconds, read as the seconds until the reset.
    let date = Duration::from_secs(1_800_000_000);
    let error = target
        .sync_state(Window::Month, 0)
        .reset_in(date)
        .await
        .err();

    assert_eq!(
        error,
        Some(ThrottleError::ResetTooFar {
            key: "example_api:main".into()
        })
    );
}
