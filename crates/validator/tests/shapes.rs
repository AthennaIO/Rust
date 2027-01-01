//! Every type of field and every option of the derive, read from JSON.

// Some fields only exist to be validated.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};

use athenna_common::prelude::*;
use athenna_validator::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Enum)]
enum Plan {
    Free,
    Pro,
}

#[derive(Debug, Validate)]
struct Category {
    name: String,
    children: Vec<Category>,
    parent: Option<Box<Category>>,
}

#[derive(Debug, Validate)]
struct Everything {
    plan: Plan,
    id: Uuid,
    extra: Value,
    password: Password,
    prices: HashMap<String, f64>,
    sorted: BTreeMap<String, Vec<u8>>,
    boxed: Box<u32>,
    #[validate(nullable)]
    nickname: Option<String>,
    #[validate(default = "pt-BR")]
    locale: String,
    #[validate(default)]
    retries: u8,
    flag: bool,
}

#[allow(clippy::unwrap_used)]
async fn details(result: Result<impl std::fmt::Debug>) -> Value {
    Value::Array(result.unwrap_err().details.clone())
}

#[tokio::test]
async fn reads_every_type() {
    let everything = Everything::validate(json!({
        "plan": "pro",
        "id": "50bc9524-c4b3-11ec-9d64-0242ac120002",
        "extra": { "any": [1, 2] },
        "password": "correct horse",
        "prices": { "basic": 9.9, "pro": "19" },
        "sorted": { "b": [1], "a": [] },
        "boxed": 7,
        "nickname": null,
        "flag": "on"
    }))
    .await
    .unwrap();

    assert_eq!(everything.plan, Plan::Pro);
    assert_eq!(
        everything.id.to_string(),
        "50bc9524-c4b3-11ec-9d64-0242ac120002"
    );
    assert_eq!(everything.extra, json!({ "any": [1, 2] }));
    assert_eq!(everything.password.expose(), "correct horse");
    assert_eq!(everything.prices["pro"], 19.0);
    assert_eq!(everything.sorted.keys().collect::<Vec<_>>(), ["a", "b"]);
    assert_eq!(*everything.boxed, 7);
    assert_eq!(everything.nickname, None);
    assert_eq!(everything.locale, "pt-BR");
    assert_eq!(everything.retries, 0);
    assert!(everything.flag);
}

#[tokio::test]
async fn reports_every_type() {
    let details = details(
        Everything::validate(json!({
            "plan": "gold",
            "id": "1",
            "password": 7,
            "prices": { "basic": "free" },
            "sorted": [],
            "boxed": "one",
            "locale": null,
            "flag": "yes"
        }))
        .await,
    )
    .await;

    assert_eq!(
        details,
        json!([
            { "message": "The selected plan is invalid", "rule": "enum", "field": "plan", "meta": { "choices": ["free", "pro"] } },
            { "message": "The id field must be a valid UUID", "rule": "uuid", "field": "id" },
            { "message": "The extra field must be defined", "rule": "required", "field": "extra" },
            { "message": "The password field must be a string", "rule": "string", "field": "password" },
            { "message": "The basic field must be a number", "rule": "number", "field": "prices.basic" },
            { "message": "The sorted field must be an object", "rule": "record", "field": "sorted" },
            { "message": "The boxed field must be a number", "rule": "number", "field": "boxed" },
            { "message": "The nickname field must be defined", "rule": "required", "field": "nickname" },
            { "message": "The locale field must be defined", "rule": "required", "field": "locale" },
            { "message": "The value must be a boolean", "rule": "boolean", "field": "flag" },
        ])
    );
}

#[tokio::test]
async fn reads_a_struct_that_contains_itself() {
    let category = Category::validate(json!({
        "name": "Books",
        "children": [{ "name": "Poems", "children": [] }],
        "parent": { "name": "All", "children": [] }
    }))
    .await
    .unwrap();

    assert_eq!(category.children[0].name, "Poems");
    assert_eq!(category.parent.unwrap().name, "All");

    let details = details(
        Category::validate(json!({ "name": "Books", "children": [{ "name": 1, "children": [] }] }))
            .await,
    )
    .await;

    assert_eq!(details[0]["field"], "children.0.name");
}

#[derive(Debug, Validate)]
struct Update {
    name: Sometimes<String>,
    phone: Sometimes<Option<String>>,
}

#[tokio::test]
async fn tells_missing_from_null() {
    let update = Update::validate(json!({ "name": null, "phone": null }))
        .await
        .unwrap();

    assert_eq!(update.name, Sometimes::Missing);
    assert_eq!(update.phone, Sometimes::Present(None));

    let update = Update::validate(json!({ "name": "Ana", "phone": "123" }))
        .await
        .unwrap();

    assert_eq!(update.name, Sometimes::Present("Ana".to_string()));
    assert_eq!(update.phone, Sometimes::Present(Some("123".to_string())));

    let update = Update::validate(json!({})).await.unwrap();

    assert!(update.name.is_missing() && update.phone.is_missing());
}

#[derive(Debug, Validate)]
struct Timestamps {
    created_by: String,
}

#[derive(Debug, Validate)]
#[validate(deny_unknown_fields)]
struct Strict {
    name: String,
    #[validate(flatten)]
    timestamps: Timestamps,
}

#[derive(Debug, Validate)]
struct Open {
    name: String,
    #[validate(unknown)]
    rest: HashMap<String, Value>,
}

#[tokio::test]
async fn handles_unknown_fields() {
    let strict = Strict::validate(json!({ "name": "Ana", "created_by": "Lima" }))
        .await
        .unwrap();

    assert_eq!(strict.timestamps.created_by, "Lima");

    let details = details(
        Strict::validate(json!({ "name": "Ana", "created_by": "Lima", "role": "admin" })).await,
    )
    .await;

    assert_eq!(
        details,
        json!([{ "message": "The role field is not allowed", "rule": "unknown", "field": "role" }])
    );

    let open = Open::validate(json!({ "name": "Ana", "role": "admin" }))
        .await
        .unwrap();

    assert_eq!(
        open.rest,
        HashMap::from([("role".to_string(), json!("admin"))])
    );
}

fn digits(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(text.chars().filter(char::is_ascii_digit).collect()),
        other => other,
    }
}

#[derive(Debug, Validate)]
struct Contact {
    #[validate(parse = digits, fixed_length(11))]
    phone: String,
    #[validate(bail(false), min_length(10), email)]
    email: String,
}

#[tokio::test]
async fn parses_before_the_rules_and_bails() {
    let contact =
        Contact::validate(json!({ "phone": "(11) 98765-4321", "email": "ana@example.com" }))
            .await
            .unwrap();

    assert_eq!(contact.phone, "11987654321");

    let details = details(Contact::validate(json!({ "phone": "123", "email": "ana" })).await).await;
    let rules: Vec<&Value> = details
        .as_array()
        .unwrap()
        .iter()
        .map(|detail| &detail["rule"])
        .collect();

    assert_eq!(
        rules,
        [
            &json!("fixed_length"),
            &json!("min_length"),
            &json!("email")
        ]
    );
}

#[derive(Debug, Validate)]
struct Many {
    names: Vec<String>,
}

#[tokio::test]
async fn keeps_the_first_hundred_problems() {
    let error = Many::validate(json!({ "names": vec![1; 1000] }))
        .await
        .unwrap_err();

    assert_eq!(error.details.len(), 100);
    assert_eq!(error.details[99]["field"], "names.99");
}
