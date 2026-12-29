//! The retry strategy and the cooldowns.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use athenna_common::prelude::*;
use athenna_throttle::prelude::*;

fn key() -> String {
    format!("test:{}", Uuid::new_v4())
}

fn api(id: &'static str) -> Target<&'static str> {
    Target::new(id)
        .with_metadata(id)
        .add_rule(Rule::per_second(1))
}

#[derive(Debug, Error)]
#[error("the API answered {status}")]
struct ApiError {
    status: u16,
}

/// Run a call whose first attempt fails, and return the targets of every attempt.
async fn fail_once<M: Clone + Send + Sync + 'static>(
    throttle: &Throttle<M>,
) -> (Result<(), Exception>, Vec<M>) {
    let used: Arc<Mutex<Vec<M>>> = Arc::default();
    let attempts = Arc::new(AtomicUsize::new(0));
    let result = throttle
        .schedule(|target| {
            let (used, attempts) = (Arc::clone(&used), Arc::clone(&attempts));

            async move {
                if let Ok(mut used) = used.lock() {
                    used.push(target.metadata().clone());
                }

                match attempts.fetch_add(1, Ordering::SeqCst) {
                    0 => Err(Exception::new("fail")),
                    _ => Ok(()),
                }
            }
        })
        .await;
    let used = used.lock().map(|used| used.clone()).unwrap_or_default();

    (result, used)
}

/// Run a call that always fails, and return how many times it ran.
async fn always_fail<M: Send + Sync + 'static>(throttle: &Throttle<M>) -> (bool, usize) {
    let attempts = Arc::new(AtomicUsize::new(0));
    let result = throttle
        .schedule(|_| {
            let attempts = Arc::clone(&attempts);

            async move {
                attempts.fetch_add(1, Ordering::SeqCst);

                Err::<(), _>(Exception::new("fail"))
            }
        })
        .await;

    (result.is_err(), attempts.load(Ordering::SeqCst))
}

#[tokio::test]
async fn without_a_strategy_the_error_returns_at_once() {
    let throttle = Throttle::build(key()).add_rule(Rule::per_second(1));

    assert_eq!(always_fail(&throttle).await, (true, 1));
}

#[tokio::test]
async fn fail_returns_the_error() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .retry_strategy(|_| Decision::fail());

    assert_eq!(always_fail(&throttle).await, (true, 1));
}

#[tokio::test]
async fn retry_calls_again() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds())
        .retry_strategy(|retry| match retry.attempt {
            1 => Decision::retry_same(),
            _ => Decision::fail(),
        });
    let (result, used) = fail_once(&throttle).await;

    assert!(result.is_ok());
    assert_eq!(used.len(), 2);
}

#[tokio::test]
async fn a_cooldown_with_fail_returns_the_error() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(1))
        .window(Window::Second, 100.milliseconds())
        .retry_strategy(|retry| match retry.attempt {
            1 => Decision::retry_same().cooldown(100.milliseconds()),
            _ => Decision::fail().cooldown(100.milliseconds()),
        });

    assert_eq!(always_fail(&throttle).await, (true, 2));
}

#[tokio::test]
async fn a_cooldown_with_retry_calls_again_after_it() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(10))
        .retry_strategy(|retry| match retry.attempt {
            1 => Decision::retry_same().cooldown(200.milliseconds()),
            _ => Decision::fail(),
        });
    let started = Instant::now();
    let (result, used) = fail_once(&throttle).await;

    assert!(result.is_ok());
    assert_eq!(used.len(), 2);
    assert!(started.elapsed() >= 190.milliseconds());
}

#[tokio::test]
async fn retry_same_uses_the_same_target() {
    let throttle = Throttle::build(key())
        .window(Window::Second, 100.milliseconds())
        .add_target(api("api0"))
        .add_target(api("api1"))
        .retry_strategy(|_| Decision::retry_same());
    let (result, used) = fail_once(&throttle).await;

    assert!(result.is_ok());
    assert_eq!(used, ["api0", "api0"]);
}

#[tokio::test]
async fn retry_other_uses_another_target() {
    let throttle = Throttle::build(key())
        .window(Window::Second, 100.milliseconds())
        .add_target(api("api0"))
        .add_target(api("api1"))
        .retry_strategy(|_| Decision::retry_other());
    let (result, used) = fail_once(&throttle).await;

    assert!(result.is_ok());
    assert_eq!(used, ["api0", "api1"]);
}

#[tokio::test]
async fn retry_other_with_one_target_uses_it_again() {
    let throttle = Throttle::build(key())
        .window(Window::Second, 100.milliseconds())
        .add_target(api("api0"))
        .retry_strategy(|_| Decision::retry_other());
    let (result, used) = fail_once(&throttle).await;

    assert!(result.is_ok());
    assert_eq!(used, ["api0", "api0"]);
}

#[tokio::test]
async fn a_cooldown_with_fail_returns_the_error_with_targets() {
    let throttle = Throttle::build(key())
        .window(Window::Second, 100.milliseconds())
        .add_target(api("api0"))
        .add_target(api("api1"))
        .retry_strategy(|retry| match retry.attempt {
            1 => Decision::retry_other().cooldown(100.milliseconds()),
            _ => Decision::fail().cooldown(100.milliseconds()),
        });

    assert_eq!(always_fail(&throttle).await, (true, 2));
}

#[tokio::test]
async fn a_cooldown_with_retry_other_moves_to_another_target_at_once() {
    let throttle = Throttle::build(key())
        .window(Window::Second, 100.milliseconds())
        .add_target(api("api0"))
        .add_target(api("api1"))
        .retry_strategy(|_| Decision::retry_other().cooldown(1.seconds()));
    let started = Instant::now();
    let (result, used) = fail_once(&throttle).await;

    assert!(result.is_ok());
    assert_eq!(used, ["api0", "api1"]);
    assert!(started.elapsed() < 500.milliseconds());
}

#[tokio::test]
async fn a_cooldown_with_retry_same_waits_for_the_same_target() {
    let throttle = Throttle::build(key())
        .window(Window::Second, 100.milliseconds())
        .add_target(api("api0"))
        .add_target(api("api1"))
        .retry_strategy(|_| Decision::retry_same().cooldown(200.milliseconds()));
    let started = Instant::now();
    let (result, used) = fail_once(&throttle).await;

    assert!(result.is_ok());
    assert_eq!(used, ["api0", "api0"]);
    assert!(started.elapsed() >= 190.milliseconds());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn the_strategy_receives_the_error_and_the_targets() {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let key = key();
    let throttle = {
        let seen = Arc::clone(&seen);

        Throttle::build(key.clone())
            .add_target(api("api0"))
            .add_target(api("api1"))
            .retry_strategy(move |retry| {
                let status = retry.error.original::<ApiError>().map(|error| error.status);

                seen.lock().unwrap().push(format!(
                    "{} {} {} {:?} {:?} {:?}",
                    retry.attempt,
                    retry.key,
                    retry.target_id,
                    retry.targets,
                    status,
                    retry.error.message
                ));

                Decision::fail()
            })
    };
    let result = throttle
        .schedule(|_| async { Err::<(), _>(ApiError { status: 429 }.into()) })
        .await;

    assert_eq!(
        result.err().map(|error| error.message.clone()).as_deref(),
        Some("the API answered 429")
    );
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [format!(
            r#"1 {key}:api0 api0 ["api0", "api1"] Some(429) "the API answered 429""#
        )]
    );
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_cooldown_outlives_a_shorter_window() {
    let throttle = Throttle::build(key())
        .add_rule(Rule::per_second(10))
        .window(Window::Second, 100.milliseconds())
        .retry_strategy(|_| Decision::fail().cooldown(500.milliseconds()));

    assert_eq!(always_fail(&throttle).await, (true, 1));

    let started = Instant::now();

    // The window ended long ago, and the rest goes on.
    sleep(250.milliseconds()).await;
    throttle.schedule(|_| async { Ok(()) }).await.unwrap();

    assert!(started.elapsed() >= 450.milliseconds());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn a_cooldown_reaches_every_throttle_with_the_same_key() {
    let key = key();
    let first = Throttle::build(key.clone())
        .add_rule(Rule::per_second(10))
        .retry_strategy(|_| Decision::fail().cooldown(300.milliseconds()));
    let second = Throttle::build(key).add_rule(Rule::per_second(10));

    always_fail(&first).await;

    let started = Instant::now();

    second.schedule(|_| async { Ok(()) }).await.unwrap();

    assert!(started.elapsed() >= 250.milliseconds());
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn on_pending_says_when_a_target_rests() {
    type Pending = (Reason, Option<String>, usize);

    let seen: Arc<Mutex<Vec<Pending>>> = Arc::default();
    let throttle = {
        let seen = Arc::clone(&seen);

        Throttle::build(key())
            .add_target(api("api0"))
            .retry_strategy(|_| Decision::fail().cooldown(1.seconds()))
            .on_pending(move |pending| {
                seen.lock().unwrap().push((
                    pending.reason,
                    pending.target_id.clone(),
                    pending.attempt,
                ));
            })
    };

    always_fail(&throttle).await;

    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [(Reason::Cooldown, Some("api0".to_string()), 1)]
    );
}
