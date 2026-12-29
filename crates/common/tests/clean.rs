//! Tests of `Clean`.

use athenna_common::prelude::*;

fn array() -> Vec<Value> {
    vec![
        json!(1),
        json!(null),
        json!(2),
        json!(3),
        json!({ "name": "Ana", "nickname": null }),
        json!(""),
        json!({}),
        json!(["hey", null]),
    ]
}

fn object() -> Value {
    json!({
        "key": "value",
        "emptyArray": [],
        "emptyObject": {},
        "nullValue": null,
        "subObject": { "name": "Ana", "array": [null] },
        "subArray": [null, 1, { "name": "Ana", "nickname": null }, {}, [], ["hey", null]]
    })
}

#[test]
fn removes_null_and_empty_texts_from_a_list() {
    assert_eq!(
        Clean::clean_array(&array()),
        [
            json!(1),
            json!(2),
            json!(3),
            json!({ "name": "Ana", "nickname": null }),
            json!({}),
            json!(["hey", null])
        ]
    );
}

#[test]
fn removes_everything_empty_from_a_list_and_what_is_inside() {
    assert_eq!(
        Clean::deep_clean_array(&array()),
        [
            json!(1),
            json!(2),
            json!(3),
            json!({ "name": "Ana" }),
            json!(["hey"])
        ]
    );
}

#[test]
fn removes_null_and_empty_texts_from_an_object() {
    assert_eq!(
        Clean::clean_object(&object()),
        json!({
            "key": "value",
            "emptyArray": [],
            "emptyObject": {},
            "subObject": { "name": "Ana", "array": [null] },
            "subArray": [null, 1, { "name": "Ana", "nickname": null }, {}, [], ["hey", null]]
        })
    );
}

#[test]
fn removes_everything_empty_from_an_object_and_what_is_inside() {
    assert_eq!(
        Clean::deep_clean_object(&object()),
        json!({ "key": "value", "subObject": { "name": "Ana" }, "subArray": [1, { "name": "Ana" }, ["hey"]] })
    );
}

/// A cursor with `page: 0` would lose its page. Node.js removed them before 5.38.0.
#[test]
fn zero_and_false_are_values() {
    let filters = json!({ "page": 0, "active": false, "search": "  " });

    assert_eq!(Clean::clean_object(&filters), filters);
    assert_eq!(
        Clean::deep_clean_object(&filters),
        json!({ "page": 0, "active": false })
    );
    assert_eq!(
        Clean::clean_array(&[json!(0), json!(false)]),
        [json!(0), json!(false)]
    );
    assert_eq!(
        Clean::clean_object(&json!({ "page": 0, "active": false, "search": "" })),
        json!({ "page": 0, "active": false })
    );
    assert_eq!(
        Clean::clean_array(&[json!(0), json!(false), json!(1), json!(null), json!("")]),
        [json!(0), json!(false), json!(1)]
    );
    assert_eq!(
        Clean::deep_clean_array(&[json!(0), json!(false), json!([])]),
        [json!(0), json!(false)]
    );
    assert_eq!(
        Clean::deep_clean_object(&json!({ "filters": filters, "list": [0, null] })),
        json!({ "filters": { "page": 0, "active": false }, "list": [0] })
    );
}

#[test]
fn other_values_stay_as_they_are() {
    assert_eq!(Clean::clean_object(&json!("text")), json!("text"));
    assert_eq!(Clean::deep_clean_object(&json!([null, 1])), json!([1]));
}
