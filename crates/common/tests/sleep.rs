//! Tests of `sleep()`. The clock of the `async` ones is paused, so they end at once and
//! the time is exact.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::time::Instant as RealInstant;

use athenna_common::prelude::*;
use tokio::time::Instant;

#[tokio::test(start_paused = true)]
async fn waits_the_exact_time() {
    for time in [
        10.milliseconds(),
        1.seconds(),
        0.01.minutes(),
        1.seconds() + 100.milliseconds(),
    ] {
        let start = Instant::now();

        sleep(time).await;

        assert_eq!(start.elapsed(), time);
    }
}

#[tokio::test(start_paused = true)]
async fn waits_between_the_checks_of_a_condition() {
    let start = Instant::now();
    let checks = AtomicU8::new(0);

    sleep_while(100.milliseconds(), async || {
        checks.fetch_add(1, Ordering::Relaxed) < 3
    })
    .await;

    assert_eq!(checks.into_inner(), 4);
    assert_eq!(start.elapsed(), 300.milliseconds());
}

#[tokio::test(start_paused = true)]
async fn does_not_wait_when_the_condition_is_false() {
    let start = Instant::now();

    sleep_while(1.hours(), async || false).await;

    assert_eq!(start.elapsed(), Duration::ZERO);
}

#[test]
fn waits_without_async() {
    let start = RealInstant::now();
    let mut checks = 0;

    sleep_sync(10.milliseconds());
    sleep_while_sync(5.milliseconds(), || {
        checks += 1;
        checks < 3
    });

    assert_eq!(checks, 3);
    assert!(start.elapsed() >= 20.milliseconds());
}

#[tokio::test(start_paused = true)]
async fn other_tasks_run_while_it_waits() {
    let done = Arc::new(AtomicBool::new(false));
    let checks = AtomicU32::new(0);
    let task = Arc::clone(&done);

    tokio::spawn(async move {
        sleep(30.milliseconds()).await;
        task.store(true, Ordering::Relaxed);
    });

    // The limit of checks is only to not run forever if it breaks.
    sleep_while(5.milliseconds(), async || {
        !done.load(Ordering::Relaxed) && checks.fetch_add(1, Ordering::Relaxed) < 1000
    })
    .await;

    assert!(done.load(Ordering::Relaxed));
    assert!(checks.into_inner() < 10);
}

#[test]
fn a_time_of_zero_does_not_wait() {
    let start = RealInstant::now();

    sleep_sync(Duration::ZERO);
    sleep_while_sync(Duration::ZERO, || false);

    assert!(start.elapsed() < 50.milliseconds());
}
