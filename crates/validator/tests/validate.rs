//! `Validate::validate`, the messages of the config and the rules of the project.

// Some fields only exist to be validated.
#![allow(dead_code)]

use std::collections::HashMap;

use athenna_common::prelude::*;
use athenna_config::Config;
use athenna_validator::prelude::*;
use serde::Deserialize;

#[derive(Debug, Validate)]
struct User {
    name: String,
}

#[test]
fn describes_the_fields_of_a_struct() {
    let schema = schemars::schema_for!(User);

    assert!(schema.get("properties").unwrap().get("name").is_some());
}

#[tokio::test]
async fn returns_the_struct_when_the_data_is_valid() {
    let user = User::validate(json!({ "name": "Ana" })).await.unwrap();

    assert_eq!(user.name, "Ana");
}

#[tokio::test]
async fn fails_with_a_validation_error_when_the_data_is_invalid() {
    let error = User::validate(json!({ "name": 10 })).await.unwrap_err();

    assert_eq!(error.status, 422);
    assert_eq!(error.code, "E_VALIDATION_ERROR");
    assert_eq!(error.message, "Validation failure");
    assert_eq!(error.to_json()["name"], "ValidationError");
    assert_eq!(
        error.to_json()["details"],
        json!([{ "message": "The name field must be a string", "rule": "string", "field": "name" }])
    );
}

#[tokio::test]
async fn validates_from_any_task() {
    let user = tokio::spawn(User::validate(json!({ "name": "Ana" })))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(user.name, "Ana");
}

#[tokio::test]
async fn fails_when_the_data_is_not_an_object() {
    let error = User::validate(json!([1])).await.unwrap_err();

    assert_eq!(
        Value::Array(error.details.clone()),
        json!([{ "message": "The data field must be an object", "rule": "object", "field": "" }])
    );
}

#[derive(Debug, Validate)]
struct Test {
    test: String,
}

#[derive(Debug, Validate)]
struct Order {
    items: Vec<Item>,
}

#[derive(Debug, Validate)]
struct Item {
    name: String,
}

#[tokio::test]
async fn uses_the_messages_of_the_config() {
    Config::set(
        "validator.messages",
        json!({
            "required": "The {{ field }} field is REQUIRED!",
            "items.*.name.string": "Each item needs a name",
            "items.0.name.required": "The first item needs a name",
        }),
    )
    .unwrap();

    let error = Test::validate(json!({ "test": null })).await.unwrap_err();

    assert_eq!(
        Value::Array(error.details.clone()),
        json!([{ "message": "The test field is REQUIRED!", "rule": "required", "field": "test" }])
    );

    let error = Order::validate(json!({ "items": [{}, { "name": 1 }] }))
        .await
        .unwrap_err();
    let messages: Vec<&Value> = error
        .details
        .iter()
        .map(|detail| &detail["message"])
        .collect();

    assert_eq!(
        messages,
        [
            &json!("The first item needs a name"),
            &json!("Each item needs a name")
        ]
    );
}

/// A rule that checks what it receives, as the rules of a project do.
struct Expect<T> {
    value: T,
    option: &'static str,
}

impl<T: PartialEq + std::fmt::Debug + Send + Sync> ValidationRule<T> for Expect<T> {
    async fn validate(&self, value: &T, field: &mut Field) -> Result<()> {
        assert_eq!(value, &self.value);
        assert_eq!(field.name(), "test");
        assert_eq!(self.option, "opt1");

        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Enum)]
enum Role {
    Admin,
    Customer,
}

/// A day written as `YYYY/MM/DD`, a type that serde reads.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(try_from = "String")]
struct Day(u16, u8, u8);

impl TryFrom<String> for Day {
    type Error = String;

    fn try_from(text: String) -> std::result::Result<Self, String> {
        let parts: Vec<&str> = text.split('/').collect();
        let number = |index: usize| {
            parts
                .get(index)
                .and_then(|part| part.parse().ok())
                .ok_or("not a day")
        };

        Ok(Day(
            number(0)?,
            number(1)?.try_into().map_err(|_| "month")?,
            number(2)?.try_into().map_err(|_| "day")?,
        ))
    }
}

#[derive(Debug, Validate)]
struct Hello {
    hello: String,
}

impl PartialEq for Hello {
    fn eq(&self, other: &Self) -> bool {
        self.hello == other.hello
    }
}

macro_rules! rule_test {
    ($name:ident, $kind:ty, $rules:meta, $data:tt) => {
        #[tokio::test]
        async fn $name() {
            #[derive(Debug, Validate)]
            struct Data {
                #[$rules]
                test: $kind,
            }

            Data::validate(json!({ "test": $data })).await.unwrap();
        }
    };
}

rule_test!(runs_a_rule_of_the_project_on_an_accepted, bool, validate(accepted, use(Expect { value: true, option: "opt1" })), "on");
rule_test!(runs_a_rule_of_the_project_on_a_day, Day, validate(use(Expect { value: Day(2024, 12, 9), option: "opt1" })), "2024/12/09");
rule_test!(runs_a_rule_of_the_project_on_a_record, HashMap<String, String>, validate(use(Expect { value: HashMap::from([("hello".to_string(), "world".to_string())]), option: "opt1" })), { "hello": "world" });
rule_test!(runs_a_rule_of_the_project_on_a_tuple, (u32, String), validate(use(Expect { value: (1, "2".to_string()), option: "opt1" })), [1, "2"]);
rule_test!(runs_a_rule_of_the_project_on_a_literal, bool, validate(literal(true), use(Expect { value: true, option: "opt1" })), true);
rule_test!(runs_a_rule_of_the_project_on_an_array, Vec<u32>, validate(use(Expect { value: vec![1, 2, 3], option: "opt1" })), [1, 2, 3]);
rule_test!(runs_a_rule_of_the_project_on_any_value, Value, validate(use(Expect { value: json!([1, 2, 3]), option: "opt1" })), [1, 2, 3]);
rule_test!(runs_a_rule_of_the_project_on_a_string, String, validate(use(Expect { value: "1".to_string(), option: "opt1" })), "1");
rule_test!(runs_a_rule_of_the_project_on_a_number, u32, validate(use(Expect { value: 1, option: "opt1" })), 1);
rule_test!(runs_a_rule_of_the_project_on_an_enum, Role, validate(use(Expect { value: Role::Admin, option: "opt1" })), "admin");
rule_test!(runs_a_rule_of_the_project_on_a_boolean, bool, validate(use(Expect { value: true, option: "opt1" })), true);
rule_test!(runs_a_rule_of_the_project_on_an_object, Hello, validate(use(Expect { value: Hello { hello: "world".into() }, option: "opt1" })), { "hello": "world" });

/// A rule that reports a problem, as a slug.
struct Slug;

impl ValidationRule<String> for Slug {
    async fn validate(&self, value: &String, field: &mut Field) -> Result<()> {
        if !value
            .chars()
            .all(|char| char.is_ascii_lowercase() || char == '-')
        {
            field.report("slug", "The {{ field }} field must be a slug");
        }

        Ok(())
    }
}

/// A rule that cannot run, as when the database is down.
struct Down;

impl ValidationRule<String> for Down {
    async fn validate(&self, _: &String, _: &mut Field) -> Result<()> {
        Err(Exception::new("the database is down"))
    }
}

#[derive(Debug, Validate)]
struct Post {
    #[validate(use(Slug))]
    slug: String,
    #[validate(each(use(Slug)))]
    tags: Vec<String>,
}

#[tokio::test]
async fn reports_the_problems_of_a_rule_of_the_project() {
    let error = Post::validate(json!({ "slug": "Hello World", "tags": ["rust", "Node"] }))
        .await
        .unwrap_err();

    assert_eq!(
        Value::Array(error.details.clone()),
        json!([
            { "message": "The slug field must be a slug", "rule": "slug", "field": "slug" },
            { "message": "The 1 field must be a slug", "rule": "slug", "field": "tags.1", "index": 1 },
        ])
    );
}

#[derive(Debug, Validate)]
struct Broken {
    #[validate(use(Down))]
    name: String,
    age: u8,
}

#[tokio::test]
async fn returns_the_error_of_a_rule_that_cannot_run() {
    let error = Broken::validate(json!({ "name": "Ana", "age": "old" }))
        .await
        .unwrap_err();

    assert_eq!(error.message, "the database is down");
    assert_eq!(error.status, 500);
}

/// A rule of the whole struct.
struct Dates;

impl ValidationRule<Trip> for Dates {
    async fn validate(&self, trip: &Trip, field: &mut Field) -> Result<()> {
        assert_eq!(field.get("start"), Some(&json!(10)));

        if trip.end < trip.start {
            field.report_on(
                "end",
                "after_start",
                "The {{ field }} field must come after the start",
            );
        }

        Ok(())
    }
}

#[derive(Debug, Validate)]
#[validate(use(Dates))]
struct Trip {
    start: u32,
    end: u32,
}

#[derive(Debug, Validate)]
struct Travel {
    trip: Trip,
}

#[tokio::test]
async fn runs_the_rules_of_a_struct_after_its_fields() {
    let error = Travel::validate(json!({ "trip": { "start": 10, "end": 5 } }))
        .await
        .unwrap_err();

    assert_eq!(
        Value::Array(error.details.clone()),
        json!([{ "message": "The end field must come after the start", "rule": "after_start", "field": "trip.end" }])
    );

    // A field that fails stops the rules of the struct.
    let error = Travel::validate(json!({ "trip": { "start": 10, "end": "x" } }))
        .await
        .unwrap_err();

    assert_eq!(error.details[0]["rule"], "number");
    assert_eq!(error.details.len(), 1);
}

/// A rule that reads the path and the siblings of its field.
struct Paths;

impl ValidationRule<String> for Paths {
    async fn validate(&self, _: &String, field: &mut Field) -> Result<()> {
        assert_eq!(field.path(), "address.city");
        assert_eq!(field.get("country"), Some(&json!("Peru")));

        field.report_on("country", "country", "The {{ field }} does not match");

        Ok(())
    }
}

#[derive(Debug, Validate)]
struct Address {
    #[validate(use(Paths))]
    city: String,
    country: String,
}

#[derive(Debug, Validate)]
struct Customer {
    address: Address,
}

#[tokio::test]
async fn reports_on_a_sibling() {
    let error = Customer::validate(json!({ "address": { "city": "Lima", "country": "Peru" } }))
        .await
        .unwrap_err();

    assert_eq!(
        Value::Array(error.details.clone()),
        json!([{ "message": "The country does not match", "rule": "country", "field": "address.country" }])
    );
}

#[test]
fn creates_a_validation_error_by_hand() {
    let exception = Exception::from(
        ValidationError::field("phone", "The phone must be digits only").rule("phone"),
    );

    assert_eq!(exception.status, 422);
    assert_eq!(
        exception.to_json()["details"],
        json!([{ "message": "The phone must be digits only", "rule": "phone", "field": "phone" }])
    );
}
