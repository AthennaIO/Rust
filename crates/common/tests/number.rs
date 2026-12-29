//! Based on `NumberTest` of the Node.js version.

use athenna_common::prelude::*;

#[test]
fn highest_lowest_and_average() {
    assert_eq!(Number::get_lower(&[1, 2, 3, 4, 5]), Some(1));
    assert_eq!(Number::get_higher(&[1, 2, 3, 4, 5]), Some(5));
    assert_eq!(Number::average(&[1.0, 2.0, 3.0, 4.0, 5.0]), Some(3.0));
    assert_eq!(Number::get_higher::<i32>(&[]), None);
    assert_eq!(Number::average(&[]), None);
}

/// The numbers are not real places, but the expected result came from Node.js.
#[test]
fn distance_between_two_places() {
    let first = Coordinate {
        latitude: -25503207.0,
        longitude: -545390592.0,
    };
    let second = Coordinate {
        latitude: -254957901.0,
        longitude: -545671577.0,
    };

    assert_eq!(Number::get_km_radius(first, first), 0.0);
    assert!((Number::get_km_radius(first, second) - 5338.683217695541).abs() < 1e-6);
}

#[test]
fn numbers_inside_a_text() {
    let text = "I've 21 years old and I've been living in Foz do Iguaçu for 19 years";

    assert_eq!(Number::extract_number(text), Some(2119));
    assert_eq!(Number::extract_numbers(text), [21, 19]);
    assert_eq!(Number::extract_number("none"), None);
    assert_eq!(Number::extract_number(&"9".repeat(30)), None);
    assert!(Number::extract_numbers("none").is_empty());
}

#[test]
fn random_integers_reach_both_ends() {
    let numbers: Vec<_> = (0..1_000).map(|_| Number::random_int(-1, 1)).collect();

    assert!([-1, 0, 1].iter().all(|number| numbers.contains(number)));
    assert!(numbers.iter().all(|number| (-1..=1).contains(number)));
    assert_eq!(Number::random_int(7, 7), 7);
    assert!((1..=3).contains(&Number::random_int(3, 1)));

    // The farthest limits, where a wrong calculation would overflow.
    Number::random_int(i64::MIN, i64::MAX);
}
