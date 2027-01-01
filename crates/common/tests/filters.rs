//! Tests of `Filters` and `FilterOptions`.

use athenna_common::prelude::*;

#[cfg(test)]
fn matches(object: Value, field: &str, op: &str, value: Value) -> bool {
    Filters::matches(&object, &[Where::new(field, op.parse().unwrap(), value)])
}

#[test]
fn matches_everything_without_conditions() {
    assert!(Filters::matches(&json!({ "name": "Ana" }), &[]));
    assert!(matches(Value::Null, "name", "=", json!("Ana")));
}

#[test]
fn ignores_conditions_on_missing_fields() {
    assert!(matches(json!({ "name": "Ana" }), "age", "=", json!(22)));
}

#[test]
fn equal_and_not_equal() {
    let object = json!({ "status": "active", "deletedAt": null, "age": 20 });

    assert!(matches(object.clone(), "status", "=", json!("active")));
    assert!(!matches(object.clone(), "status", "=", json!("pending")));
    assert!(matches(object.clone(), "status", "!=", json!("pending")));
    assert!(!matches(object.clone(), "status", "!=", json!("active")));
    assert!(matches(object.clone(), "deletedAt", "=", Value::Null));
    assert!(!matches(object.clone(), "deletedAt", "!=", Value::Null));
    assert!(matches(
        json!({ "deletedAt": "2024-01-01" }),
        "deletedAt",
        "!=",
        Value::Null
    ));
    assert!(matches(object, "age", "=", json!(20.0)));
}

#[test]
fn comparisons() {
    let object = json!({ "age": 20, "name": "Bia" });

    assert!(matches(object.clone(), "age", ">", json!(19)));
    assert!(!matches(object.clone(), "age", ">", json!(20)));
    assert!(matches(object.clone(), "age", ">=", json!(20)));
    assert!(!matches(object.clone(), "age", ">=", json!(21)));
    assert!(matches(object.clone(), "age", "<", json!(21)));
    assert!(!matches(object.clone(), "age", "<", json!(20)));
    assert!(matches(object.clone(), "age", "<=", json!(20)));
    assert!(!matches(object.clone(), "age", "<=", json!(19)));
    assert!(matches(object.clone(), "name", ">", json!("Ana")));

    // JavaScript converts "19" to a number here. Rust does not.
    assert!(!matches(object, "age", ">", json!("19")));
}

#[test]
fn in_and_not_in() {
    let object = json!({ "status": "active" });

    assert!(matches(
        object.clone(),
        "status",
        "in",
        json!(["active", "pending"])
    ));
    assert!(!matches(object.clone(), "status", "in", json!(["pending"])));
    assert!(!matches(object.clone(), "status", "in", json!("active")));
    assert!(matches(
        object.clone(),
        "status",
        "not_in",
        json!(["pending"])
    ));
    assert!(!matches(
        object.clone(),
        "status",
        "not_in",
        json!(["active"])
    ));
    assert!(!matches(object, "status", "not_in", json!("pending")));
}

#[test]
fn contains_in_texts_in_any_case() {
    let object = json!({ "name": "Ana Lima" });

    assert!(matches(object.clone(), "name", "contains", json!("lima")));
    assert!(!matches(object.clone(), "name", "contains", json!("bia")));
    assert!(matches(
        object.clone(),
        "name",
        "not_contains",
        json!("bia")
    ));
    assert!(!matches(object, "name", "not_contains", json!("LIMA")));
}

#[test]
fn contains_in_lists() {
    let object = json!({ "tags": ["node", "typescript"], "age": 20 });

    assert!(matches(object.clone(), "tags", "contains", json!("node")));
    assert!(!matches(
        object.clone(),
        "tags",
        "contains",
        json!("python")
    ));
    assert!(matches(
        object.clone(),
        "tags",
        "not_contains",
        json!("python")
    ));
    assert!(!matches(
        object.clone(),
        "tags",
        "not_contains",
        json!("node")
    ));
    assert!(!matches(object.clone(), "age", "contains", json!("2")));
    assert!(matches(object, "age", "not_contains", json!("2")));
}

#[test]
fn between_and_not_between() {
    let object = json!({ "age": 20 });

    assert!(matches(object.clone(), "age", "between", json!([18, 30])));
    assert!(matches(object.clone(), "age", "between", json!([20, 20])));
    assert!(!matches(object.clone(), "age", "between", json!([21, 30])));
    assert!(matches(
        object.clone(),
        "age",
        "not_between",
        json!([21, 30])
    ));
    assert!(!matches(
        object.clone(),
        "age",
        "not_between",
        json!([18, 30])
    ));

    for wrong in [json!([18]), json!(18), json!([1, 2, 3])] {
        assert!(!matches(object.clone(), "age", "between", wrong.clone()));
        assert!(!matches(object.clone(), "age", "not_between", wrong));
    }
}

#[test]
fn all_the_conditions_must_match() {
    let object = json!({ "status": "active", "age": 20 });
    let active = Where::new("status", WhereOperator::Equal, "active");

    assert!(Filters::matches(
        &object,
        &[
            active.clone(),
            Where::new("age", WhereOperator::GreaterOrEqual, 18)
        ]
    ));
    assert!(!Filters::matches(
        &object,
        &[active, Where::new("age", WhereOperator::GreaterOrEqual, 21)]
    ));
}

/// In Node.js an unknown operator matches everything. Here it cannot be created.
#[test]
fn knows_the_operators() {
    assert!(Filters::is_operator("in"));
    assert!(Filters::is_operator("not_between"));
    assert!(!Filters::is_operator("like"));
    assert!(!Filters::is_operator(""));
    assert_eq!(Filters::operators()[0], WhereOperator::Equal);
    assert!(
        serde_json::from_value::<Where>(json!({ "field": "a", "op": "like", "value": 1 })).is_err()
    );
}

#[test]
fn reads_and_writes_the_json_of_node() {
    let json = json!({
        "page": 1,
        "limit": 20,
        "search": "ana",
        "select": ["id"],
        "includes": ["avatar"],
        "where": [{ "field": "age", "op": ">=", "value": 18 }],
        "order_by": [{ "field": "name", "direction": "DESC" }]
    });
    let filters: FilterOptions = serde_json::from_value(json.clone()).unwrap();

    assert_eq!(
        filters.wheres[0],
        Where::new("age", WhereOperator::GreaterOrEqual, 18)
    );
    assert_eq!(filters.order_by[0].direction, Direction::Desc);
    assert_eq!(serde_json::to_value(&filters).unwrap(), json);

    let empty: FilterOptions = serde_json::from_value(json!({})).unwrap();

    assert_eq!(empty, FilterOptions::default());
    assert_eq!((empty.page, empty.limit), (0, 10));
    assert_eq!(
        filters.pagination(),
        PaginationOptions {
            page: 1,
            limit: 20,
            ..Default::default()
        }
    );
}
