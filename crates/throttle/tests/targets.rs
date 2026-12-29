//! The targets: their rules, their metadata and how a throttle picks them.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use athenna_common::prelude::*;
use athenna_throttle::prelude::*;

fn key() -> String {
    format!("test:{}", Uuid::new_v4())
}

fn api(id: &str) -> Target<&'static str> {
    let url = match id {
        "api1" => "http://api1.example.com",
        "api2" => "http://api2.example.com",
        _ => "http://api3.example.com",
    };

    Target::new(id).with_metadata(url)
}

/// Run `amount` calls at once and return when the last one ended.
#[allow(clippy::unwrap_used)]
async fn run<M: Send + Sync + 'static>(throttle: &Throttle<M>, amount: usize) -> Vec<String> {
    let mut calls = Vec::new();

    for _ in 0..amount {
        let throttle = throttle.clone();

        calls.push(tokio::spawn(async move {
            throttle
                .schedule(|target| async move { Ok(target.id().to_string()) })
                .await
        }));
    }

    let mut ids = Vec::new();

    for call in calls {
        ids.push(call.await.unwrap().unwrap());
    }

    ids
}

/// Fill the target for 5 seconds, as an API that said it has no calls left.
#[allow(clippy::unwrap_used)]
async fn fill(throttle: &Throttle<&'static str>, id: &str) {
    throttle
        .get_target(api(id))
        .unwrap()
        .sync_state(Window::Second, 0)
        .reset_in(5.seconds())
        .await
        .unwrap();
}

/// Run two calls that wait at a gate, and return the targets they used.
#[allow(clippy::unwrap_used)]
async fn two_at_once(throttle: &Throttle<&'static str>) -> Vec<&'static str> {
    let used: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let calls: Vec<_> = (0..2)
        .map(|_| {
            let (throttle, used, gate) = (throttle.clone(), Arc::clone(&used), Arc::clone(&gate));

            tokio::spawn(async move {
                throttle
                    .schedule(|target| {
                        let (used, gate) = (Arc::clone(&used), Arc::clone(&gate));

                        async move {
                            used.lock().unwrap().push(*target.metadata());
                            let _pass = gate.acquire().await;

                            Ok(*target.metadata())
                        }
                    })
                    .await
            })
        })
        .collect();
    let started = Instant::now();

    while used.lock().unwrap().len() < 2 {
        assert!(started.elapsed() < 1.seconds());
        sleep(5.milliseconds()).await;
    }

    gate.add_permits(2);

    let mut results = Vec::new();

    for call in calls {
        results.push(call.await.unwrap().unwrap());
    }

    let mut used = used.lock().unwrap().clone();

    used.sort_unstable();
    results.sort_unstable();
    assert_eq!(used, results);
    results
}

#[tokio::test]
async fn one_target_spreads_the_calls() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds())
        .add_target(api("api1"));
    let started = Instant::now();
    let ids = run(&throttle, 5).await;

    assert_eq!(ids, ["api1"; 5]);
    assert!(started.elapsed() >= 400.milliseconds());
}

#[tokio::test]
async fn set_targets_adds_many_targets() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds())
        .set_targets([api("api1")]);
    let started = Instant::now();
    let ids = run(&throttle, 5).await;

    assert_eq!(ids, ["api1"; 5]);
    assert!(started.elapsed() >= 400.milliseconds());
}

#[tokio::test]
async fn the_error_of_the_function_is_returned_with_targets() {
    let result = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .add_target(api("api1"))
        .schedule(|_| async { Err::<(), _>(Exception::new("failed")) })
        .await;

    assert!(result.is_err());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_full_target_is_skipped() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .add_target(api("api1"))
        .add_target(api("api2"));

    fill(&throttle, "api1").await;

    let url = throttle
        .schedule(|target| async move { Ok(*target.metadata()) })
        .await
        .unwrap();

    assert_eq!(url, "http://api2.example.com");
}

#[tokio::test]
async fn a_full_target_is_skipped_by_calls_at_once() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds())
        .add_target(api("api1"))
        .add_target(api("api2"))
        .max_concurrent(2);

    fill(&throttle, "api1").await;

    assert_eq!(
        two_at_once(&throttle).await,
        ["http://api2.example.com", "http://api2.example.com"]
    );
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_full_target_is_skipped_by_the_round_robin() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .add_target(api("api1"))
        .add_target(api("api2"))
        .target_selection_strategy(Selection::RoundRobin);

    fill(&throttle, "api1").await;

    let url = throttle
        .schedule(|target| async move { Ok(*target.metadata()) })
        .await
        .unwrap();

    assert_eq!(url, "http://api2.example.com");
}

#[tokio::test]
async fn a_full_target_is_skipped_by_the_round_robin_with_calls_at_once() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds())
        .add_target(api("api1"))
        .add_target(api("api2"))
        .target_selection_strategy(Selection::RoundRobin)
        .max_concurrent(2);

    fill(&throttle, "api1").await;

    assert_eq!(
        two_at_once(&throttle).await,
        ["http://api2.example.com", "http://api2.example.com"]
    );
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_round_robin_rotates_the_targets_in_order() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(100))
        .set_targets([api("api1"), api("api2"), api("api3")])
        .target_selection_strategy(Selection::RoundRobin);
    let mut ids = Vec::new();

    for _ in 0..6 {
        ids.extend(run(&throttle, 1).await);
    }

    let all = ["api1", "api2", "api3"];
    let first = all.iter().position(|id| *id == ids[0]).unwrap();
    let expected: Vec<_> = (0..6).map(|call| all[(first + call) % 3]).collect();

    assert_eq!(ids, expected);
}

#[tokio::test]
async fn the_round_robin_rotates_the_targets_of_calls_at_once() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(10))
        .add_target(api("api1"))
        .add_target(api("api2"))
        .target_selection_strategy(Selection::RoundRobin)
        .max_concurrent(2);

    assert_eq!(
        two_at_once(&throttle).await,
        ["http://api1.example.com", "http://api2.example.com"]
    );
}

#[tokio::test]
async fn each_throttle_starts_the_round_robin_at_a_random_target() {
    let mut firsts = Vec::new();

    for _ in 0..20 {
        let throttle = Throttle::build(key())
            .add_rule(Rule::per_second(100))
            .add_target(api("api1"))
            .add_target(api("api2"))
            .target_selection_strategy(Selection::RoundRobin);

        firsts.extend(run(&throttle, 1).await);
    }

    assert!(firsts.iter().any(|id| id == "api1"));
    assert!(firsts.iter().any(|id| id == "api2"));
}

#[tokio::test]
async fn a_target_without_rules_fails_when_the_throttle_has_none() {
    let code = Throttle::build(key())
        .add_target(api("api1"))
        .schedule(|_| async { Ok(()) })
        .await
        .err()
        .map(|error| error.code.clone());

    assert_eq!(code.as_deref(), Some("E_MISSING_RULE_ERROR"));
}

#[tokio::test]
async fn targets_with_rules_of_their_own_need_none_in_the_throttle() {
    let result = Throttle::build(key())
        .add_target(api("api1").add_rule(Rule::per_second(1)))
        .schedule(|_| async { Ok(()) })
        .await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn the_rules_of_a_target_spread_its_calls() {
    let throttle = Throttle::build(key())
        .window(Window::Second, 100.milliseconds())
        .add_target(api("api1").add_rule(Rule::per_second(1)));
    let started = Instant::now();

    run(&throttle, 5).await;

    assert!(started.elapsed() >= 400.milliseconds());
}

#[tokio::test]
async fn the_rules_of_the_throttle_may_come_after_its_targets() {
    let throttle = Throttle::build(key())
        .add_target(api("api1"))
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds());
    let started = Instant::now();

    run(&throttle, 3).await;

    assert!(started.elapsed() >= 200.milliseconds());
}

#[tokio::test]
async fn targets_with_different_types_of_metadata_fail() {
    let code = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .add_target(Target::new("first").with_metadata("first-key"))
        .add_target(Target::new("second").with_metadata(7_u8))
        .schedule(|_| async { Ok(()) })
        .await
        .err()
        .map(|error| error.code.clone());

    assert_eq!(code.as_deref(), Some("E_MIXED_METADATA_ERROR"));
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_target_of_a_call_without_targets_uses_the_key_of_the_throttle() {
    let key = key();
    let throttle = Throttle::build(key.clone()).add_rule(Rule::per_second(1));
    let (id, target_key) = throttle
        .schedule(|target| async move {
            assert_eq!(target.metadata(), &());

            Ok((target.id().to_string(), target.get_key()?.to_string()))
        })
        .await
        .unwrap();

    assert_eq!(id, "");
    assert_eq!(target_key, key);
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_target_of_a_call_has_its_metadata_and_its_counters() {
    let key = key();
    let throttle =
        Throttle::build(key.clone()).add_target(api("api1").add_rule(Rule::per_second(1)));
    let (url, target_key) = throttle
        .schedule(|target| async move { Ok((*target.metadata(), target.get_key()?.to_string())) })
        .await
        .unwrap();

    assert_eq!(url, "http://api1.example.com");
    assert_eq!(target_key, format!("{key}:api1"));
}

#[test]
fn the_metadata_never_shows_in_the_debug() {
    let target = Target::new("main").with_metadata("secret-key");

    assert!(!format!("{target:?}").contains("secret-key"));
}
