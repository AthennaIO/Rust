//! The JSON Schema that both derives write.

// Some fields only exist to be described.
#![allow(dead_code)]

use std::collections::HashMap;

use athenna_common::prelude::*;
use athenna_validator::prelude::*;
use athenna_validator::schemars::{JsonSchema, SchemaGenerator, schema_for};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Enum)]
enum Plan {
    Free,
    Pro,
}

/// A new user.
#[derive(Debug, Validate)]
#[serde(rename_all = "camelCase")]
#[validate(deny_unknown_fields)]
struct CreateUser {
    /// The name shown in the profile.
    #[validate(min_length(2), max_length(60), example = "Ana")]
    full_name: String,
    #[validate(email)]
    email: String,
    #[validate(range(18, 120))]
    age: Option<u8>,
    #[validate(nullable)]
    phone: Option<String>,
    plan: Plan,
    #[validate(default = "pt-BR")]
    locale: String,
    #[validate(each(uuid), not_empty, distinct)]
    tag_ids: Vec<String>,
    #[validate(regex("^[a-z-]+$"), in(["ana-lima", "lima"]))]
    slug: Sometimes<String>,
    #[validate(positive, without_decimals)]
    total: f64,
    #[validate(not_in(["root"]), literal("yes"))]
    answer: Option<String>,
    #[validate(max_length(3))]
    prices: HashMap<String, f64>,
    #[validate(confirmed)]
    password: Password,
    nickname: Sometimes<Option<String>>,
    #[serde(rename = "id")]
    identifier: Uuid,
    #[validate(url)]
    website: Option<String>,
}

#[test]
fn describes_the_rules() {
    let schema = schema_for!(CreateUser);

    assert_eq!(
        serde_json::to_value(&schema).unwrap(),
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "title": "CreateUser",
            "type": "object",
            "description": "A new user.",
            "properties": {
                "fullName": { "type": "string", "minLength": 2, "maxLength": 60, "description": "The name shown in the profile.", "examples": ["Ana"] },
                "email": { "type": "string", "format": "email" },
                "age": { "type": ["integer", "null"], "format": "uint8", "minimum": 18, "maximum": 120 },
                "phone": { "type": ["string", "null"] },
                "plan": { "type": "string", "enum": ["free", "pro"] },
                "locale": { "type": "string", "default": "pt-BR" },
                "tagIds": { "type": "array", "items": { "type": "string", "format": "uuid" }, "minItems": 1, "uniqueItems": true },
                "slug": { "type": ["string", "null"], "pattern": "^[a-z-]+$", "enum": ["ana-lima", "lima", null] },
                "total": { "type": "integer", "exclusiveMinimum": 0 },
                "answer": { "anyOf": [{ "type": "string", "not": { "enum": ["root"] }, "const": "yes" }, { "type": "null" }] },
                "prices": { "type": "object", "additionalProperties": { "type": "number", "format": "double" }, "maxProperties": 3 },
                "passwordConfirmation": { "type": "string", "format": "password", "writeOnly": true, "description": "The same value as `password`." },
                "password": { "type": "string", "format": "password", "writeOnly": true },
                "nickname": { "type": ["string", "null"] },
                "id": { "type": "string", "format": "uuid" },
                "website": { "type": ["string", "null"] },
            },
            "required": ["fullName", "email", "phone", "plan", "tagIds", "total", "prices", "password", "passwordConfirmation", "id"],
            "additionalProperties": false,
        })
    );
}

/// A user, as the API returns it.
#[derive(Serialize, Schema)]
struct User {
    /// The name shown in the profile.
    #[schema(example = "Ana")]
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    age: Option<u8>,
    phone: Option<String>,
    #[serde(skip)]
    secret: String,
    #[serde(flatten)]
    timestamps: Timestamps,
}

#[derive(Serialize, Schema)]
struct Timestamps {
    created_at: String,
}

#[derive(Serialize, Schema)]
struct Single<T> {
    data: T,
}

#[derive(Serialize, Schema)]
struct Paginated<T> {
    data: Vec<T>,
    total: u64,
}

#[test]
fn describes_the_output() {
    let schema = schema_for!(User);

    assert_eq!(
        serde_json::to_value(&schema).unwrap(),
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "title": "User",
            "type": "object",
            "description": "A user, as the API returns it.",
            "properties": {
                "name": { "type": "string", "description": "The name shown in the profile.", "examples": ["Ana"] },
                "age": { "type": ["integer", "null"], "format": "uint8", "minimum": 0, "maximum": 255 },
                "phone": { "type": ["string", "null"] },
                "created_at": { "type": "string" },
            },
            "required": ["name", "phone", "created_at"],
        })
    );
}

#[test]
fn names_the_generic_structs_by_their_types() {
    let mut generator = SchemaGenerator::default();

    generator.subschema_for::<Single<User>>();
    generator.subschema_for::<Paginated<User>>();
    generator.subschema_for::<Single<Timestamps>>();

    let names: Vec<&String> = generator.definitions().keys().collect();

    assert_eq!(
        names,
        [
            "Single_for_User",
            "User",
            "Paginated_for_User",
            "Single_for_Timestamps",
            "Timestamps"
        ]
    );
    assert_eq!(Single::<User>::schema_name(), "Single_for_User");
}

#[test]
fn keeps_two_structs_with_the_same_name() {
    mod first {
        use athenna_validator::prelude::*;

        #[derive(Validate)]
        pub struct Body {
            pub name: String,
        }
    }

    mod second {
        use athenna_validator::prelude::*;

        #[derive(Validate)]
        pub struct Body {
            pub age: u8,
        }
    }

    let mut generator = SchemaGenerator::default();

    generator.subschema_for::<first::Body>();
    generator.subschema_for::<second::Body>();

    assert_eq!(generator.definitions().len(), 2);
}

/// Every payload that the validator accepts fits the schema of the struct.
#[tokio::test]
async fn accepts_only_what_the_schema_describes() {
    let schema = serde_json::to_value(schema_for!(CreateUser)).unwrap();
    let validator = jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .unwrap();
    let payloads = [
        json!({
            "fullName": "Ana Lima",
            "email": "ana@example.com",
            "phone": null,
            "plan": "pro",
            "tagIds": ["50bc9524-c4b3-11ec-9d64-0242ac120002"],
            "total": 10,
            "prices": {},
            "password": "correct horse",
            "passwordConfirmation": "correct horse",
            "id": "50bc9524-c4b3-11ec-9d64-0242ac120002"
        }),
        json!({
            "fullName": "Lima",
            "email": "lima@example.com",
            "age": 30,
            "phone": "123",
            "plan": "free",
            "locale": "en",
            "tagIds": ["50bc9524-c4b3-11ec-9d64-0242ac120002", "9b2f5c1e-8a4d-4c3b-9f6e-2d1a0b9c8e7f"],
            "slug": "lima",
            "total": 1,
            "answer": "yes",
            "prices": { "basic": 9.9 },
            "password": "correct horse",
            "passwordConfirmation": "correct horse",
            "nickname": null,
            "id": "9b2f5c1e-8a4d-4c3b-9f6e-2d1a0b9c8e7f",
            "website": "example.com"
        }),
    ];

    for payload in payloads {
        CreateUser::validate(payload.clone()).await.unwrap();

        let errors: Vec<String> = validator
            .iter_errors(&payload)
            .map(|error| error.to_string())
            .collect();

        assert!(errors.is_empty(), "{errors:?}");
    }

    // And the schema refuses what the validator refuses.
    let wrong = json!({ "fullName": "A", "email": "ana", "plan": "gold", "tagIds": [], "total": -1, "prices": {}, "password": "x", "id": "1", "role": "admin" });

    assert!(CreateUser::validate(wrong.clone()).await.is_err());
    assert!(!validator.is_valid(&wrong));
}

/// A form whose confirmation is only required with the new password.
#[derive(Debug, Validate)]
#[serde(rename_all = "camelCase")]
#[validate(deny_unknown_fields)]
struct ChangeProfile {
    #[validate(confirmed)]
    new_password: Option<Password>,
    #[validate(nullable, confirmed)]
    pin: Option<String>,
}

#[tokio::test]
async fn names_the_confirmation_in_the_case_of_the_struct() {
    let schema = serde_json::to_value(schema_for!(ChangeProfile)).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();

    assert_eq!(schema["required"], json!(["pin"]));
    assert_eq!(
        schema["properties"]["newPasswordConfirmation"]["description"],
        "The same value as `newPassword`, when `newPassword` has a value."
    );

    for payload in [
        json!({ "pin": null }),
        json!({ "newPassword": null, "pin": null }),
        json!({ "newPassword": "secret", "newPasswordConfirmation": "secret", "pin": "1234", "pinConfirmation": "1234" }),
    ] {
        ChangeProfile::validate(payload.clone()).await.unwrap();
        assert!(validator.is_valid(&payload), "{payload}");
    }

    for payload in [
        json!({ "newPassword": "secret", "pin": null }),
        json!({ "newPassword": "secret", "newPasswordConfirmation": "other", "pin": null }),
    ] {
        let error = ChangeProfile::validate(payload.clone()).await.unwrap_err();

        assert_eq!(error.details[0]["rule"], "confirmed");
        assert_eq!(error.details[0]["field"], "newPassword");
    }
}

/// A struct that serde also reads, with a default of serde on an `Option`.
#[derive(Debug, Serialize, Deserialize, Validate)]
struct Settings {
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    retries: u8,
}

#[tokio::test]
async fn follows_the_defaults_of_serde() {
    let settings = Settings::validate(json!({})).await.unwrap();

    assert_eq!(settings.theme, None);
    assert_eq!(settings.retries, 0);
}

#[derive(Serialize, Schema)]
#[serde(rename_all = "camelCase")]
struct Profile {
    full_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    nickname: Option<String>,
    phone: Option<String>,
    plan: Plan,
    #[serde(flatten)]
    timestamps: Timestamps,
}

/// Every output fits the schema that describes it.
#[test]
fn writes_only_what_the_schema_describes() {
    let schema = serde_json::to_value(schema_for!(Paginated<Profile>)).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let profile = |nickname: Option<&str>, plan| Profile {
        full_name: "Ana Lima".into(),
        nickname: nickname.map(Into::into),
        phone: None,
        plan,
        timestamps: Timestamps {
            created_at: "2026-12-26".into(),
        },
    };
    let output = serde_json::to_value(Paginated {
        data: vec![profile(None, Plan::Free), profile(Some("Ana"), Plan::Pro)],
        total: 2,
    })
    .unwrap();
    let errors: Vec<String> = validator
        .iter_errors(&output)
        .map(|error| error.to_string())
        .collect();

    assert!(errors.is_empty(), "{errors:?}");
    assert!(!validator.is_valid(&json!({ "data": [{ "fullName": "Ana" }], "total": 1 })));
}

#[derive(Serialize, Schema)]
struct Tagged {
    id: u64,
    #[serde(flatten)]
    extra: HashMap<String, u32>,
}

#[derive(Debug, Validate)]
struct Preferences {
    theme: String,
    #[validate(unknown)]
    rest: HashMap<String, Value>,
}

/// A flattened map and a field of the unknown keys let other keys in.
#[test]
fn lets_in_the_keys_of_a_flattened_map() {
    let tagged = serde_json::to_value(schema_for!(Tagged)).unwrap();
    let settings = serde_json::to_value(schema_for!(Preferences)).unwrap();

    assert_eq!(
        tagged["additionalProperties"],
        json!({ "type": "integer", "format": "uint32", "minimum": 0 })
    );
    assert_eq!(
        tagged["properties"],
        json!({ "id": { "type": "integer", "format": "uint64", "minimum": 0 } })
    );
    assert_eq!(settings["additionalProperties"], json!(true));
    assert_eq!(
        serde_json::to_value(schema_for!(Profile))
            .unwrap()
            .get("additionalProperties"),
        None
    );
}
