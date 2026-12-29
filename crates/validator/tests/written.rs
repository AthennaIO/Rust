//! The JSON of a value that was read: what a request keeps once its parts are validated.
#![allow(clippy::unwrap_used, dead_code)]

use std::collections::HashMap;

use athenna_common::prelude::*;
use athenna_validator::prelude::*;
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Enum)]
enum Plan {
    Free,
    Pro,
}

#[derive(Debug, Validate)]
struct Address {
    #[validate(trim)]
    city: String,
}

/// A point that only serde reads.
#[derive(Debug, Deserialize)]
struct Point {
    x: i32,
    y: i32,
}

impl schemars::JsonSchema for Point {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Point".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "object" })
    }
}

#[derive(Debug, Validate)]
#[serde(rename_all = "camelCase")]
struct Profile {
    #[validate(trim, min_length(2))]
    full_name: String,
    age: u8,
    nickname: Option<String>,
    bio: Option<String>,
    phone: Sometimes<Option<String>>,
    site: Sometimes<String>,
    plan: Plan,
    active: bool,
    password: Password,
    #[validate(default = 1)]
    page: u32,
    #[validate(each(trim))]
    tags: Vec<String>,
    #[validate(compact)]
    points: Vec<Point>,
    address: Option<Address>,
    prices: HashMap<String, f64>,
    boxed: Box<u32>,
    #[serde(skip)]
    cache: String,
}

async fn written<T: Validate>(data: Value) -> Value {
    let value = T::validate(data.clone()).await.unwrap();

    value.__to_value(&data)
}

#[tokio::test]
async fn writes_the_values_after_their_rules_and_types() {
    let data = json!({
        "fullName": "  Ana Lima  ",
        "age": "42",
        "bio": null,
        "phone": null,
        "plan": "pro",
        "active": "true",
        "password": "correct horse",
        "tags": [" rust ", "node"],
        "points": [null, { "x": 1, "y": 2 }, ""],
        "address": { "city": " Lima ", "zip": "15001" },
        "prices": { "basic": "9.9" },
        "boxed": "7",
        "cache": "from the client",
        "role": "admin",
    });

    assert_eq!(
        written::<Profile>(data).await,
        json!({
            "fullName": "Ana Lima",
            "age": 42,
            "bio": null,
            "phone": null,
            "plan": "pro",
            "active": true,
            "password": "correct horse",
            "page": 1,
            "tags": ["rust", "node"],
            "points": [{ "x": 1, "y": 2 }],
            "address": { "city": "Lima" },
            "prices": { "basic": 9.9 },
            "boxed": 7,
        })
    );
}

#[derive(Debug, Validate)]
struct Timestamps {
    created_by: String,
}

#[derive(Debug, Validate)]
struct Open {
    #[validate(trim)]
    name: String,
    #[validate(flatten)]
    timestamps: Timestamps,
    #[validate(unknown)]
    rest: HashMap<String, Value>,
}

#[tokio::test]
async fn keeps_the_fields_of_a_flattened_struct_and_the_unknown_ones() {
    let data = json!({ "name": " Ana ", "created_by": "Lima", "role": "admin" });

    assert_eq!(
        written::<Open>(data).await,
        json!({ "name": "Ana", "created_by": "Lima", "role": "admin" })
    );
}

fn digits(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(text.chars().filter(char::is_ascii_digit).collect()),
        other => other,
    }
}

#[derive(Debug, Validate)]
struct Signup {
    #[validate(parse = digits)]
    phone: String,
    #[validate(confirmed)]
    password: Password,
}

#[tokio::test]
async fn leaves_out_the_confirmation_and_writes_what_was_parsed() {
    let data = json!({
        "phone": "(11) 98765-4321",
        "password": "correct horse",
        "password_confirmation": "correct horse",
    });

    assert_eq!(
        written::<Signup>(data).await,
        json!({ "phone": "11987654321", "password": "correct horse" })
    );
}

#[derive(Debug, Validate)]
struct Huge {
    big: u128,
    small: i8,
    ratio: f32,
}

#[tokio::test]
async fn writes_a_number_too_big_for_json_as_a_text() {
    let data = json!({ "big": "18446744073709551616", "small": -3, "ratio": 0.5 });

    assert_eq!(
        written::<Huge>(data).await,
        json!({ "big": "18446744073709551616", "small": -3, "ratio": 0.5 })
    );
}
