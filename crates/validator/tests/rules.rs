//! The rules of `#[validate(...)]`, each with a value that passes and one that fails.

// Some fields only exist to be validated.
#![allow(dead_code)]

use athenna_common::prelude::*;
use athenna_validator::prelude::*;

/// The rules that failed, of a payload.
#[allow(clippy::unwrap_used)]
async fn failed<T: Validate + std::fmt::Debug>(data: Value) -> Vec<String> {
    match T::validate(data).await {
        Ok(_) => Vec::new(),
        Err(error) => error
            .details
            .iter()
            .map(|detail| detail["rule"].as_str().unwrap().to_string())
            .collect(),
    }
}

/// The messages that failed, of a payload.
#[allow(clippy::unwrap_used)]
async fn messages<T: Validate + std::fmt::Debug>(data: Value) -> Vec<String> {
    match T::validate(data).await {
        Ok(_) => Vec::new(),
        Err(error) => error
            .details
            .iter()
            .map(|detail| detail["message"].as_str().unwrap().to_string())
            .collect(),
    }
}

#[derive(Debug, Validate)]
struct Texts {
    #[validate(email)]
    value: String,
}

#[derive(Debug, Validate)]
struct Url {
    #[validate(url)]
    value: String,
}

#[derive(Debug, Validate)]
struct Formats {
    #[validate(uuid(4))]
    uuid: Option<String>,
    #[validate(regex(r"^\d{5}-\d{3}$"))]
    zip: Option<String>,
    #[validate(regex("(?i)^ana$"))]
    name: Option<String>,
    #[validate(alpha)]
    alpha: Option<String>,
    #[validate(alpha(allow_spaces, allow_dashes))]
    words: Option<String>,
    #[validate(alpha_numeric(allow_underscores))]
    handle: Option<String>,
    #[validate(ascii)]
    ascii: Option<String>,
    #[validate(ip_address)]
    ip: Option<String>,
    #[validate(ip_address(6))]
    ipv6: Option<String>,
    #[validate(hex_code)]
    color: Option<String>,
    #[validate(jwt)]
    token: Option<String>,
    #[validate(coordinates)]
    place: Option<String>,
    #[validate(starts_with("+55"), ends_with("0"))]
    phone: Option<String>,
}

#[tokio::test]
async fn checks_emails() {
    for email in [
        "ana@example.com",
        "ana.lima+news@mail.example.com",
        "josé@example.com.br",
    ] {
        assert!(
            failed::<Texts>(json!({ "value": email })).await.is_empty(),
            "{email}"
        );
    }

    for email in [
        "ana",
        "ana@",
        "@example.com",
        "ana@example",
        "ana@@example.com",
        "ana lima@example.com",
        "ana..lima@example.com",
        "ana@-example.com",
    ] {
        assert_eq!(
            failed::<Texts>(json!({ "value": email })).await,
            ["email"],
            "{email}"
        );
    }
}

#[tokio::test]
async fn checks_urls() {
    for url in [
        "https://example.com",
        "http://example.com:3000/users?page=1",
        "ftp://files.example.com",
        "http://127.0.0.1",
        "http://localhost:3000",
        "https://ana:secret@example.com",
        "example.com",
        "www.example.com/users?page=1",
        "example.com:8080/a?b=1",
        "localhost:3000",
        "1.2.3.4",
        "127.0.0.1:6379",
        "example.com/redirect?to=https://example.org",
    ] {
        assert!(
            failed::<Url>(json!({ "value": url })).await.is_empty(),
            "{url}"
        );
    }

    for url in [
        "example",
        "123",
        "42",
        "1.5",
        "0x7f.1",
        "//example.com",
        "ana@example.com",
        "mailto:ana@example.com",
        "javascript:alert(1)",
        "javascript://example.com/%0Aalert(1)",
        "https://",
        "https://exa mple.com",
        "https://example",
    ] {
        assert_eq!(
            failed::<Url>(json!({ "value": url })).await,
            ["url"],
            "{url}"
        );
    }
}

#[tokio::test]
async fn checks_formats() {
    let valid = json!({
        "uuid": "9b2f5c1e-8a4d-4c3b-9f6e-2d1a0b9c8e7f",
        "zip": "01310-100",
        "name": "ANA",
        "alpha": "José",
        "words": "Ana Maria-Lima",
        "handle": "ana_lima7",
        "ascii": "Ana!",
        "ip": "192.168.0.1",
        "ipv6": "::1",
        "color": "#ff0000",
        "token": "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl",
        "place": "-23.5505, -46.6333",
        "phone": "+5511900000000"
    });

    assert!(failed::<Formats>(valid).await.is_empty());

    let invalid = json!({
        "uuid": "50bc9524-c4b3-11ec-9d64-0242ac120002",
        "zip": "01310100",
        "name": "Lima",
        "alpha": "Ana7",
        "words": "Ana_Lima",
        "handle": "ana-lima",
        "ascii": "Ação",
        "ip": "localhost",
        "ipv6": "127.0.0.1",
        "color": "#ff00f",
        "token": "a.b",
        "place": "91,0",
        "phone": "11900000001"
    });

    assert_eq!(
        failed::<Formats>(invalid).await,
        [
            "uuid",
            "regex",
            "regex",
            "alpha",
            "alpha",
            "alpha_numeric",
            "ascii",
            "ip_address",
            "ip_address",
            "hex_code",
            "jwt",
            "coordinates",
            "starts_with"
        ]
    );
}

#[tokio::test]
async fn regex_digits_are_any_digit() {
    // Without `(?-u)`, `\d` also finds the digits of other scripts.
    assert!(
        failed::<Formats>(json!({ "zip": "٠١٣١٠-١٠٠" }))
            .await
            .is_empty()
    );
}

#[derive(Debug, Validate)]
struct Lengths {
    #[validate(min_length(2), max_length(4))]
    name: Option<String>,
    #[validate(fixed_length(3))]
    code: Option<String>,
    #[validate(min_length(1), max_length(2))]
    tags: Option<Vec<String>>,
    #[validate(fixed_length(1))]
    prices: Option<std::collections::HashMap<String, u32>>,
    #[validate(not_empty, distinct)]
    ids: Option<Vec<u32>>,
    #[validate(distinct("id"))]
    items: Option<Vec<Value>>,
    #[validate(compact, max_length(2))]
    names: Option<Vec<String>>,
}

#[tokio::test]
async fn checks_lengths() {
    assert_eq!(
        failed::<Lengths>(json!({ "name": "A", "code": "ab", "tags": [], "prices": {}, "ids": [], "items": [{ "id": 1 }, { "id": 1 }] })).await,
        ["min_length", "fixed_length", "array.min_length", "record.fixed_length", "not_empty", "distinct"]
    );
    assert_eq!(
        messages::<Lengths>(json!({ "name": "Maria", "tags": ["a", "b", "c"], "ids": [1, 1] }))
            .await,
        [
            "The name field must not be greater than 4 characters",
            "The tags field must not have more than 2 items",
            "The ids field has duplicate values",
        ]
    );

    let lengths = Lengths::validate(json!({ "name": "Ação", "names": ["Ana", null, "", "Lima"] }))
        .await
        .unwrap();

    assert_eq!(lengths.names.unwrap(), ["Ana", "Lima"]);
}

#[derive(Debug, Validate)]
struct Numbers {
    #[validate(min(18), max(120))]
    age: Option<u8>,
    #[validate(range(0.5, 10))]
    rate: Option<f64>,
    #[validate(positive)]
    price: Option<f64>,
    #[validate(negative)]
    debt: Option<i32>,
    #[validate(decimal(0, 2))]
    total: Option<f64>,
    #[validate(without_decimals)]
    count: Option<f64>,
    #[validate(in([1, 2, 3]))]
    level: Option<u8>,
}

#[tokio::test]
async fn checks_numbers() {
    assert!(failed::<Numbers>(json!({ "age": "18", "rate": 0.5, "price": 0.01, "debt": -1, "total": 9.99, "count": 3.0, "level": 2 })).await.is_empty());
    assert_eq!(
        messages::<Numbers>(json!({ "age": 17, "rate": 11, "price": 0, "debt": 0, "total": 1.234, "count": 1.5, "level": 4 })).await,
        [
            "The age field must be at least 18",
            "The rate field must be between 0.5 and 10",
            "The price field must be positive",
            "The debt field must be negative",
            "The total field must have 0-2 decimal places",
            "The count field must be an integer",
            "The selected level is not in 1,2,3",
        ]
    );
}

#[tokio::test]
async fn reads_numbers_strictly() {
    for (value, rule) in [
        (json!(""), "number"),
        (json!(" "), "number"),
        (json!(true), "number"),
        (json!("inf"), "number"),
        (json!("NaN"), "number"),
        (json!("0x10"), "number"),
        (json!(1.5), "without_decimals"),
        (json!(-1), "min"),
        (json!(256), "max"),
    ] {
        assert_eq!(
            failed::<Numbers>(json!({ "age": value })).await,
            [rule],
            "{value}"
        );
    }

    assert!(failed::<Numbers>(json!({ "age": " 42 " })).await.is_empty());
    assert!(failed::<Numbers>(json!({ "age": 42.0 })).await.is_empty());
}

#[derive(Debug, Validate)]
struct Choices {
    #[validate(in(["admin", "user"]))]
    role: Option<String>,
    #[validate(not_in(["root"]))]
    login: Option<String>,
    #[validate(literal("yes"))]
    answer: Option<String>,
    #[validate(accepted)]
    terms: Option<bool>,
}

#[tokio::test]
async fn checks_choices() {
    assert!(
        failed::<Choices>(
            json!({ "role": "admin", "login": "ana", "answer": "yes", "terms": "on" })
        )
        .await
        .is_empty()
    );
    assert_eq!(
        messages::<Choices>(
            json!({ "role": "owner", "login": "root", "answer": "no", "terms": false })
        )
        .await,
        [
            "The selected role is invalid",
            "The selected login is invalid",
            "The answer field must be yes",
            "The terms field must be accepted",
        ]
    );
}

#[derive(Debug, Validate)]
struct Transforms {
    #[validate(trim, to_lower_case)]
    email: String,
    #[validate(to_upper_case)]
    code: String,
    #[validate(to_camel_case)]
    key: String,
    #[validate(escape)]
    bio: String,
}

#[tokio::test]
async fn transforms_texts() {
    let transforms = Transforms::validate(json!({
        "email": "  Ana@Example.COM ",
        "code": "ab-1",
        "key": "user_name",
        "bio": "<b>Ana</b> & 'Lima'"
    }))
    .await
    .unwrap();

    assert_eq!(transforms.email, "ana@example.com");
    assert_eq!(transforms.code, "AB-1");
    assert_eq!(transforms.key, "userName");
    assert_eq!(
        transforms.bio,
        "&lt;b&gt;Ana&lt;&#x2F;b&gt; &amp; &#x27;Lima&#x27;"
    );
}

#[derive(Debug, Validate)]
struct SignUp {
    #[validate(confirmed)]
    password: Password,
    #[validate(same_as("email"))]
    email_again: Option<String>,
    email: String,
    #[validate(not_same_as("email"))]
    backup_email: Option<String>,
}

#[tokio::test]
async fn compares_fields() {
    assert!(
        failed::<SignUp>(json!({ "password": "secret", "password_confirmation": "secret", "email": "a@example.com", "email_again": "a@example.com", "backup_email": "b@example.com" }))
            .await
            .is_empty()
    );
    assert_eq!(
        messages::<SignUp>(json!({ "password": "secret", "email": "a@example.com", "email_again": "b@example.com", "backup_email": "a@example.com" })).await,
        [
            "The password field and password_confirmation field must be the same",
            "The email_again field and email field must be the same",
            "The backup_email field and email field must be different",
        ]
    );
}

#[derive(Debug, Validate)]
struct Shipping {
    method: String,
    #[validate(required_when("method", "=", "delivery"))]
    address: Option<String>,
    #[validate(required_when("total", ">", 100))]
    insurance: Option<bool>,
    total: u32,
    #[validate(required_if_exists("phone"))]
    phone_country: Option<String>,
    phone: Option<String>,
    #[validate(required_if_missing(["email", "phone"]))]
    document: Option<String>,
    email: Option<String>,
}

#[tokio::test]
async fn requires_options_by_other_fields() {
    assert!(
        failed::<Shipping>(json!({ "method": "pickup", "total": 10, "email": "a@example.com" }))
            .await
            .is_empty()
    );

    let fields: Vec<String> =
        Shipping::validate(json!({ "method": "delivery", "total": 200, "phone": "123" }))
            .await
            .unwrap_err()
            .details
            .iter()
            .map(|detail| detail["field"].as_str().unwrap().to_string())
            .collect();

    assert_eq!(fields, ["address", "insurance", "phone_country"]);
    assert_eq!(
        failed::<Shipping>(json!({ "method": "pickup", "total": 10 })).await,
        ["required"]
    );
}

#[derive(Debug, Validate)]
struct Tags {
    #[validate(each(trim, min_length(2), in(["rust", "node"])))]
    names: Vec<String>,
    #[validate(each(min(1)))]
    scores: std::collections::HashMap<String, u8>,
}

#[tokio::test]
async fn checks_each_item() {
    let tags = Tags::validate(json!({ "names": [" rust "], "scores": { "ana": 2 } }))
        .await
        .unwrap();

    assert_eq!(tags.names, ["rust"]);

    let error = Tags::validate(json!({ "names": ["rust", "r", "go"], "scores": { "ana": 0 } }))
        .await
        .unwrap_err();

    assert_eq!(
        Value::Array(error.details.clone()),
        json!([
            { "message": "The 1 field must have at least 2 characters", "rule": "min_length", "field": "names.1", "index": 1, "meta": { "min": 2 } },
            { "message": "The selected 2 is invalid", "rule": "in", "field": "names.2", "index": 2 },
            { "message": "The ana field must be at least 1", "rule": "min", "field": "scores.ana", "meta": { "min": 1 } },
        ])
    );
}

#[derive(Debug, Validate)]
struct Floats {
    #[validate(max(1.1), range(0, 1.1), decimal(0, 1))]
    rate: f32,
}

#[tokio::test]
async fn compares_f32_as_written() {
    assert!(failed::<Floats>(json!({ "rate": 1.1 })).await.is_empty());
    assert_eq!(failed::<Floats>(json!({ "rate": 1.2 })).await, ["max"]);
}

#[derive(Debug, Validate)]
struct Terms {
    #[validate(accepted)]
    terms: bool,
}

#[tokio::test]
async fn accepts_the_texts_of_a_checkbox() {
    for value in [
        json!("on"),
        json!("1"),
        json!("yes"),
        json!("true"),
        json!(true),
        json!(1),
    ] {
        assert!(
            failed::<Terms>(json!({ "terms": value })).await.is_empty(),
            "{value}"
        );
    }

    for value in [json!("off"), json!("no"), json!(false), json!(0), json!(2)] {
        assert_eq!(
            failed::<Terms>(json!({ "terms": value })).await,
            ["accepted"],
            "{value}"
        );
    }
}
