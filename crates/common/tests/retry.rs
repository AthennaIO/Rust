//! Tests of `Retry`.

use std::io::ErrorKind;
use std::sync::atomic::{AtomicU32, Ordering};

use athenna_common::prelude::*;
use tokio::time::Instant;

fn read(path: &str) -> Result<String> {
    Ok(std::fs::read_to_string(path)?)
}

fn not_found(error: &Exception) -> bool {
    error
        .original::<std::io::Error>()
        .is_some_and(|error| error.kind() == ErrorKind::NotFound)
}

#[tokio::test(start_paused = true)]
async fn returns_the_first_error_when_the_time_ends() {
    let start = Instant::now();
    let attempts = AtomicU32::new(0);
    let result: Result<()> = Retry::build()
        .set_timeout(500.milliseconds())
        .when_error(|_| true)
        .retry(async || {
            let attempt = attempts.fetch_add(1, Ordering::Relaxed) + 1;

            Err(Exception::new(format!("attempt {attempt}")))
        })
        .await;

    assert_eq!(result.unwrap_err().message, "attempt 1");
    assert!(attempts.into_inner() > 1);
    assert!(start.elapsed() <= 500.milliseconds());
    assert!(start.elapsed() > 400.milliseconds());
}

#[tokio::test(start_paused = true)]
async fn an_error_of_the_system_is_retried_too() {
    let result = Retry::build()
        .set_timeout(500.milliseconds())
        .when_error(not_found)
        .retry(async || read("READMEE.md"))
        .await;

    assert!(not_found(&result.unwrap_err()));
}

#[tokio::test]
async fn returns_the_result() {
    let text = Retry::build()
        .when_error(not_found)
        .retry(async || read("README.md"))
        .await;

    assert!(text.unwrap().contains("athenna-common"));
}

#[tokio::test(start_paused = true)]
async fn waits_more_each_time_until_the_limit() {
    let start = Instant::now();
    let times = std::sync::Mutex::new(Vec::new());
    let result: Result<()> = Retry::build()
        .set_timeout(10.seconds())
        .set_max_delay(2.seconds())
        .when_error(|error| error.status == 429)
        .retry(async || {
            times.lock().unwrap().push(start.elapsed());

            Err(Exception::new("slow down").status(429))
        })
        .await;
    let times = times.into_inner().unwrap();
    let waits: Vec<_> = times.windows(2).map(|pair| pair[1] - pair[0]).collect();

    assert_eq!(result.unwrap_err().status, 429);
    assert!(waits.is_sorted(), "{waits:?}");
    assert!(
        (2.seconds()..2.01.seconds()).contains(waits.last().unwrap()),
        "{waits:?}"
    );
    assert!((10..20).contains(&times.len()), "{times:?}");
}

#[tokio::test]
async fn does_not_repeat_an_error_that_was_not_accepted() {
    let attempts = AtomicU32::new(0);
    let result: Result<()> = Retry::build()
        .when_error(|error| error.status == 429)
        .retry(async || {
            attempts.fetch_add(1, Ordering::Relaxed);

            Err(Exception::new("wrong field").status(422))
        })
        .await;

    assert_eq!(result.unwrap_err().status, 422);
    assert_eq!(attempts.into_inner(), 1);
}

#[tokio::test(start_paused = true)]
async fn limits_how_many_run_together() {
    let (running, highest) = (AtomicU32::new(0), AtomicU32::new(0));
    let retrier = Retry::build().set_concurrency(3).when_error(|_| false);
    let all = (0..10).concurrently(async |position| {
        retrier
            .retry(async || {
                let now = running.fetch_add(1, Ordering::Relaxed) + 1;

                highest.fetch_max(now, Ordering::Relaxed);
                sleep(1.seconds()).await;
                running.fetch_sub(1, Ordering::Relaxed);

                Ok(position)
            })
            .await
    });
    let counts = async {
        sleep(10.milliseconds()).await;

        (retrier.working(), retrier.pending())
    };

    let (results, counts) = tokio::join!(all, counts);

    assert_eq!(counts, (3, 7));
    assert_eq!(results.unwrap(), (0..10).collect::<Vec<_>>());
    assert_eq!(highest.into_inner(), 3);
    assert_eq!((retrier.working(), retrier.pending()), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn stops_retrying_when_the_call_is_dropped() {
    let attempts = AtomicU32::new(0);
    let retrier = Retry::build().when_error(|_| true);
    let call = retrier.retry(async || {
        attempts.fetch_add(1, Ordering::Relaxed);

        Err::<(), _>(Exception::new("busy"))
    });

    assert!(tokio::time::timeout(50.milliseconds(), call).await.is_err());

    let when_stopped = attempts.load(Ordering::Relaxed);

    sleep(200.milliseconds()).await;

    assert!(when_stopped > 1);
    assert_eq!(attempts.into_inner(), when_stopped);
    assert_eq!((retrier.retrying(), retrier.working()), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn counts_the_calls_that_wait_for_their_next_attempt() {
    let retrier = Retry::build().when_error(|_| true);
    let call = retrier.retry(async || Err::<(), _>(Exception::new("busy")));
    let counts = async {
        sleep(1.milliseconds()).await;

        (retrier.retrying(), retrier.working())
    };

    let (_, counts) = tokio::join!(tokio::time::timeout(20.milliseconds(), call), counts);

    assert_eq!(counts, (1, 1));
}

#[tokio::test]
async fn impossible_limits_do_not_stop_the_application() {
    for amount in [0, usize::MAX] {
        let retrier = Retry::build().set_concurrency(amount).when_error(|_| false);

        assert_eq!(retrier.retry(async || Ok(1)).await.unwrap(), 1);
    }
}
