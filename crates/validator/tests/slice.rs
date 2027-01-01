//! The first slice: a struct with texts, numbers, options, lists and a nested struct.

// Some fields only exist to be validated.
#![allow(dead_code)]

use athenna_common::prelude::*;
use athenna_validator::prelude::*;

#[derive(Debug, Validate)]
struct Address {
    #[validate(min_length(2))]
    city: String,
}

#[derive(Debug, Validate)]
#[serde(rename_all = "camelCase")]
struct CreateUser {
    #[validate(trim, min_length(2), max_length(10))]
    name: String,
    age: Option<u8>,
    #[validate(each(uuid), max_length(2))]
    tag_ids: Vec<String>,
    address: Address,
}

#[tokio::test]
async fn reads_a_valid_payload() {
    let user = CreateUser::validate(json!({
        "name": "  Ana ",
        "age": "42",
        "tagIds": ["50bc9524-c4b3-11ec-9d64-0242ac120002"],
        "address": { "city": "Lima" }
    }))
    .await
    .unwrap();

    assert_eq!(user.name, "Ana");
    assert_eq!(user.age, Some(42));
    assert_eq!(user.address.city, "Lima");
}

#[tokio::test]
async fn collects_every_error_with_its_path() {
    let error = CreateUser::validate(json!({
        "name": "A",
        "age": 300,
        "tagIds": ["1", "50bc9524-c4b3-11ec-9d64-0242ac120002"],
        "address": { "city": 7 }
    }))
    .await
    .unwrap_err();

    assert_eq!(error.status, 422);
    assert_eq!(error.code, "E_VALIDATION_ERROR");
    assert_eq!(
        Value::Array(error.details.clone()),
        json!([
            { "message": "The name field must have at least 2 characters", "rule": "min_length", "field": "name", "meta": { "min": 2 } },
            { "message": "The age field must not be greater than 255", "rule": "max", "field": "age", "meta": { "max": 255 } },
            { "message": "The 0 field must be a valid UUID", "rule": "uuid", "field": "tagIds.0", "index": 0 },
            { "message": "The city field must be a string", "rule": "string", "field": "address.city" },
        ])
    );
}

#[tokio::test]
async fn reports_missing_fields() {
    let error = CreateUser::validate(json!({})).await.unwrap_err();
    let fields: Vec<&Value> = error
        .details
        .iter()
        .map(|detail| &detail["field"])
        .collect();

    assert_eq!(
        fields,
        [&json!("name"), &json!("tagIds"), &json!("address")]
    );
}

#[test]
fn writes_the_schema() {
    let schema = schemars::schema_for!(CreateUser);

    println!("{}", serde_json::to_string_pretty(&schema).unwrap());
}
