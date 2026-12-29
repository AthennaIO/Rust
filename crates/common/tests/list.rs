//! Tests of `List`.

use athenna_common::prelude::*;

#[test]
fn removes_the_repeated_items() {
    let numbers: Vec<u8> = (1..=5).chain(1..=5).collect();

    assert_eq!(numbers.unique(), [1, 2, 3, 4, 5]);

    let users = [
        json!({ "name": "Ana" }),
        json!({ "name": "Bia" }),
        json!({ "name": "Ana" }),
    ];

    assert_eq!(
        users.unique_by(|user| user["name"].to_string()),
        [json!({ "name": "Ana" }), json!({ "name": "Bia" })]
    );
}

#[test]
fn chooses_a_random_item() {
    let values = ["a", "b", "c"];
    let chosen: Vec<_> = (0..300).filter_map(|_| values.random()).collect();

    assert!(values.iter().all(|value| chosen.contains(&value)));
    assert_eq!(Vec::<u8>::new().random(), None);
}

#[test]
fn shuffles_every_order() {
    let mut seen = std::collections::HashSet::new();

    for _ in 0..600 {
        let mut numbers = [1, 2, 3];

        numbers.shuffle();
        seen.insert(numbers);
    }

    assert_eq!(seen.len(), 6);

    let mut empty: [u8; 0] = [];

    empty.shuffle();
}

#[test]
fn groups_and_indexes_by_a_key() {
    let users = [
        json!({ "id": 1, "role": "admin" }),
        json!({ "id": 2, "role": "user" }),
        json!({ "id": 3, "role": "admin" }),
    ];
    let groups = users.group_by(|user| user["role"].as_str().unwrap_or_default().to_string());
    let by_id = users.key_by(|user| user["id"].as_u64());

    assert_eq!(groups.keys().collect::<Vec<_>>(), ["admin", "user"]);
    assert_eq!(groups["admin"].len(), 2);
    assert_eq!(by_id[&Some(3)]["role"], "admin");
}

/// What Node.js had in `array.athenna`, done with Rust.
#[test]
fn the_rest_comes_from_rust() {
    assert_eq!([1, 2, 3].iter().sum::<i32>(), 6);
    assert_eq!(["a", "b", "c"].concat(), "abc");

    let mut rows = [["b", "2"], ["a", "1"]];

    rows.sort_by_key(|row| row[0]);

    assert_eq!(rows[0], ["a", "1"]);
}
