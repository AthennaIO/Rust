//! The tests of the asserts.

use std::panic::{AssertUnwindSafe, catch_unwind};

use athenna_test::prelude::*;
use serde::Serialize;
use serde_json::json;

/// The message of the assert that failed.
fn failure(assert: impl FnOnce()) -> String {
    let Err(error) = catch_unwind(AssertUnwindSafe(assert)) else {
        return "the assert passed".to_string();
    };

    match error.downcast::<String>() {
        Ok(message) => *message,
        Err(_) => "the panic has no text".to_string(),
    }
}

#[derive(Serialize)]
struct User {
    name: String,
    email: String,
    roles: Vec<&'static str>,
}

#[test]
fn a_subset_of_a_struct_or_of_json() {
    let user = User {
        name: "Ana".to_string(),
        email: "ana@example.com".to_string(),
        roles: vec!["admin", "staff"],
    };

    assert_subset!(user, json!({ "name": "Ana", "roles": ["staff"] }));
    assert_subset!(json!([{ "id": 1 }, { "id": 2 }]), json!([{ "id": 2 }]));
    assert_not_subset!(user, json!({ "name": "Lima" }));
    assert_not_subset!(user, json!({ "roles": ["owner"] }));
}

#[test]
fn a_failed_subset_shows_both_sides_and_the_message() {
    let message = failure(|| {
        assert_subset!(
            json!({ "name": "Ana" }),
            json!({ "name": "Lima" }),
            "the user {}",
            7
        )
    });

    assert_eq!(
        message,
        "the user 7\nthe value does not contain the subset\n  value: {\"name\":\"Ana\"}\n  subset: {\"name\":\"Lima\"}"
    );
    assert!(
        failure(|| assert_not_subset!(json!({ "name": "Ana" }), json!({})))
            .starts_with("the value contains the subset")
    );
}

#[test]
fn match_uses_a_regular_expression() {
    let order = String::from("order 1234");

    assert_match!(order, r"^order \d+$");
    assert_match!("ação", r"^\w+$");
    assert_not_match!(order, r"^user");
    assert_eq!(
        failure(|| assert_match!("order", r"\d")),
        "the text does not match `\\d`\n  text: \"order\""
    );
    assert_eq!(
        failure(|| assert_not_match!("order 1", r"\d")),
        "the text matches `\\d`\n  text: \"order 1\""
    );
}

#[test]
#[should_panic(expected = "`(` is not a valid regular expression")]
fn an_invalid_regular_expression_fails() {
    assert_match!("order", "(");
}

#[test]
fn close_takes_integers_and_floats() {
    assert_close!(1.5, 1.0, 0.5);
    assert_close!(10, 9.9, 0.2);
    assert_not_close!(2.0, 1.0, 0.5);
    assert_eq!(
        failure(|| assert_close!(2.0, 1.0, 0.5)),
        "2 is not within 0.5 of 1"
    );
    assert_eq!(failure(|| assert_not_close!(1, 1, 0)), "1 is within 0 of 1");
}

#[test]
fn close_fails_for_a_number_that_is_not_a_number() {
    assert_eq!(
        failure(|| assert_close!(f64::NAN, 1.0, 0.5)),
        "NaN is not within 0.5 of 1"
    );
    assert_ne!(
        failure(|| assert_close!(f64::INFINITY, f64::INFINITY, 0.1)),
        "the assert passed"
    );
    assert_not_close!(f64::NAN, 1.0, 0.5);
}

#[test]
fn same_members_ignore_the_order_but_count_each_item() {
    assert_same_members!(vec!["Ana", "Lima"], ["Lima", "Ana"]);
    assert_same_members!(
        vec![json!({ "id": 1 }), json!({ "id": 2 })],
        [json!({ "id": 2 }), json!({ "id": 1 })]
    );
    assert_not_same_members!(vec![1, 2, 2], [1, 1, 2]);
    assert_not_same_members!(vec![1, 2], [1, 2, 2]);
    assert_eq!(
        failure(|| assert_same_members!(vec![1, 2], [1, 3])),
        "the lists do not have the same items\n  list: [1, 2]\n  expected: [1, 3]"
    );
}

#[test]
fn include_members_takes_a_part_of_the_list() {
    assert_include_members!(vec!["Ana", "Lima", "Rio"], ["Rio", "Ana"]);
    assert_include_members!(vec![1, 2], Vec::<i32>::new());
    assert_not_include_members!(vec!["Ana", "Lima"], ["Ana", "Rio"]);
    assert_eq!(
        failure(|| assert_include_members!(vec![1, 2], [2, 3, 4])),
        "the list does not have [3, 4]\n  list: [1, 2]"
    );
    assert_eq!(
        failure(|| assert_not_include_members!(vec![1, 2], [2])),
        "the list has every item of [2]\n  list: [1, 2]"
    );
}
