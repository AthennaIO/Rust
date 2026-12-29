//! Tests of `concurrently`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use athenna_common::prelude::*;
use tokio::time::Instant;

#[tokio::test]
async fn runs_for_each_item() {
    let results = vec![1, 2, 3]
        .concurrently(async |number| Ok(number + 1))
        .await;

    assert_eq!(results.unwrap(), [2, 3, 4]);
}

#[tokio::test]
async fn gives_the_position() {
    let numbers = [1, 2, 3];
    let results = numbers
        .iter()
        .enumerate()
        .concurrently(async |(position, number)| Ok(number + position + 1))
        .await;

    assert_eq!(results.unwrap(), [2, 4, 6]);
}

#[tokio::test]
async fn the_list_can_be_used_inside() {
    let numbers = [1, 2, 3];
    let results = numbers
        .iter()
        .enumerate()
        .concurrently(async |(position, number)| Ok(number + numbers[position]))
        .await;

    assert_eq!(results.unwrap(), [2, 4, 6]);
}

#[tokio::test]
async fn accepts_maps_and_empty_lists() {
    let ages = BTreeMap::from([("Ana", 20), ("Bia", 30)]);
    let results = ages
        .concurrently(async |(name, age)| Ok(format!("{name} {age}")))
        .await;

    assert_eq!(results.unwrap(), ["Ana 20", "Bia 30"]);

    let empty: Vec<u8> = vec![];

    assert!(
        empty
            .concurrently(async |number| Ok(number))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test(start_paused = true)]
async fn runs_together_and_keeps_the_order() {
    let start = Instant::now();
    let results = vec![3, 1, 2]
        .concurrently(async |seconds| {
            sleep(seconds.seconds()).await;

            Ok(seconds)
        })
        .await;

    assert_eq!(results.unwrap(), [3, 1, 2]);
    assert_eq!(start.elapsed(), 3.seconds());
}

#[tokio::test(start_paused = true)]
async fn respects_the_limit() {
    for (limit, seconds) in [(0, 10), (1, 10), (4, 3), (10, 1), (50, 1)] {
        let start = Instant::now();
        let results = (0..10)
            .concurrently_with_limit(limit, async |number| {
                sleep(1.seconds()).await;

                Ok(number)
            })
            .await;

        assert_eq!(results.unwrap(), Vec::from_iter(0..10));
        assert_eq!(start.elapsed(), seconds.seconds(), "limit {limit}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_error_cancels_the_others() {
    let (started, finished) = (AtomicU32::new(0), AtomicU32::new(0));
    let result = (1..=10)
        .concurrently_with_limit(3, async |number| {
            started.fetch_add(1, Ordering::Relaxed);
            sleep(number.seconds()).await;

            if number == 2 {
                return Err(Exception::new("failed").status(409));
            }

            finished.fetch_add(1, Ordering::Relaxed);

            Ok(())
        })
        .await;

    sleep(1.hours()).await;

    assert_eq!(result.unwrap_err().status, 409);
    assert_eq!(finished.into_inner(), 1);
    assert_eq!(started.into_inner(), 4);
}
