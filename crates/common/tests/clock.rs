//! `Clock::now()` and the travels of the tests, as `Mock.useFakeTimers()` in Node.js.
#![cfg(feature = "testing")]

use std::thread::sleep;

use athenna_common::prelude::*;

#[test]
fn now_is_the_time_of_the_computer_to_the_microsecond() {
    let before = Timestamp::now();
    let now = Clock::now();

    assert_eq!(now.subsec_nanosecond() % 1000, 0);
    assert!(now >= before - 1.milliseconds());
    assert!(now <= Timestamp::now());
}

#[test]
fn a_travel_moves_the_clock_and_stops_it_there() {
    let today = Clock::now();

    Clock::travel(2.days());

    let there = Clock::now();

    sleep(5.milliseconds());

    assert_eq!(Clock::now(), there);
    assert!(there >= today + 2.days());
    assert!(there < today + 2.days() + 1.seconds());

    Clock::travel(1.hours());

    assert_eq!(Clock::now(), there + 1.hours());
}

#[test]
fn a_travel_to_a_time_leaves_out_what_is_below_a_microsecond() {
    let noon = Timestamp::new(1_800_000_000, 123_456_789).unwrap();
    let past = Timestamp::new(1_000_000_000, 0).unwrap();

    Clock::travel_to(noon);

    assert_eq!(
        Clock::now(),
        Timestamp::new(1_800_000_000, 123_456_000).unwrap()
    );

    Clock::travel_to(past);

    assert_eq!(Clock::now(), past);
}

#[test]
fn freeze_stops_the_clock_where_it_is() {
    Clock::freeze();

    let frozen = Clock::now();

    sleep(5.milliseconds());

    assert_eq!(Clock::now(), frozen);
    assert!(frozen <= Timestamp::now());
}

#[test]
fn travel_back_and_the_restore_of_the_fakes_give_back_the_time_of_the_computer() {
    let today = Clock::now();

    Clock::travel(1.weeks());
    Clock::travel_back();

    assert!(Clock::now() < today + 1.days());

    Clock::travel(1.weeks());
    athenna_common::__private::restore_fakes();

    assert!(Clock::now() < today + 1.days());
}
