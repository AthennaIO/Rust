//! The values of `logging.hidden` are never written.

mod support;

use athenna_common::{Exception, Secret};
use athenna_config::Config;
use athenna_logger::prelude::*;
use serde::Serialize;
use serde_json::json;

#[test]
fn the_fields_of_the_default_list_are_hidden_at_any_depth() {
    support::logger("json").info(json!({
        "msg": "Signed in",
        "user": { "name": "Ana", "password": "p4ss", "accessToken": "t0k3n" },
        "headers": { "Authorization": "Bearer t0k3n", "Cookie": "session=1", "x-api-key": "k3y" },
        "webhookSignature": "s1gn",
        "client_secret": 42,
        "tokens": ["a", "b"],
    }));

    let json = support::json();

    assert_eq!(
        json["user"],
        json!({ "name": "Ana", "password": "***", "accessToken": "***" })
    );
    assert_eq!(
        json["headers"],
        json!({ "Authorization": "***", "Cookie": "***", "x-api-key": "***" })
    );
    assert_eq!(json["webhookSignature"], "***");
    assert_eq!(json["client_secret"], "***");
    assert_eq!(json["tokens"], json!(["a", "b"]));
}

#[test]
fn every_formatter_writes_the_hidden_values() {
    for formatter in ["cli", "simple", "message", "none", "json"] {
        support::logger(formatter).info(json!({ "password": "p4ss" }));

        let line = support::line();

        assert!(
            !line.contains("p4ss") && line.contains("***"),
            "{formatter}: {line}"
        );
    }
}

#[test]
fn a_query_and_the_password_of_a_url_are_hidden_in_any_text() {
    support::logger("cli").warn("GET https://ana:p4ss@example.com/hook?page=2&token=t0k3n failed");

    assert_eq!(
        support::line(),
        "[  warn  ] GET https://ana:***@example.com/hook?page=2&token=*** failed"
    );
}

#[derive(Serialize)]
struct Account {
    name: String,
    key: Secret<String>,
}

#[test]
fn a_secret_is_always_hidden() {
    support::logger("json").info(Account {
        name: "Ana".into(),
        key: Secret::new("k3y".into()),
    });

    let json = support::json();

    assert_eq!(json["name"], "Ana");
    assert_eq!(json["key"], "***");
}

#[test]
fn the_details_of_an_exception_are_hidden() {
    let error = Exception::new("the payment failed")
        .details([json!({ "card_token": "t0k3n" })])
        .other_infos(json!({ "client_secret": "s3cr3t", "amount": 70 }));

    support::logger("json").error(json!({ "error": error.to_log() }));

    let line = support::line();

    assert!(
        !line.contains("t0k3n") && !line.contains("s3cr3t"),
        "{line}"
    );
    assert!(line.contains(r#""amount":70"#), "{line}");
}

#[test]
fn the_headers_and_the_body_of_a_request_are_hidden() {
    let request = RequestLog {
        method: "POST".into(),
        url: "https://example.com/login?api_key=k3y".into(),
        path: "/login".into(),
        status: 200,
        headers: json!({ "authorization": "Bearer t0k3n" }),
        body: json!({ "email": "ana@example.com", "password": "p4ss" }),
        response_headers: json!({ "set-cookie": "session=1" }),
        ..RequestLog::default()
    };

    Log::vanilla(support::memory("request").as_json())
        .unwrap()
        .info(&request);

    let line = support::line();

    for secret in ["t0k3n", "p4ss", "session=1", "k3y"] {
        assert!(!line.contains(secret), "{secret}: {line}");
    }

    assert!(line.contains("ana@example.com"), "{line}");
}

#[test]
fn the_fields_of_create_are_hidden() {
    let log = support::logger("json").create(json!({ "namespace": "Billing", "apiKey": "k3y" }));

    log.info("Charged");

    let json = support::json();

    assert_eq!(json["namespace"], "Billing");
    assert_eq!(json["apiKey"], "***");
}

#[test]
fn the_project_adds_a_name_to_the_list() {
    let mut hidden = Config::get::<Logging>().hidden.clone();

    hidden.push("document".into());
    Config::set("logging.hidden", hidden).unwrap();

    support::logger("json").info(json!({ "customer_document": "123", "password": "p4ss" }));

    let json = support::json();

    assert_eq!(json["customer_document"], "***");
    assert_eq!(json["password"], "***");
}

#[test]
fn an_empty_list_hides_only_the_secrets() {
    Config::set("logging.hidden", Vec::<String>::new()).unwrap();

    support::logger("json").info(json!({
        "password": "p4ss",
        "url": "/a?token=t0k3n",
        "key": Secret::new("k3y".to_string()),
    }));

    let json = support::json();

    assert_eq!(json["password"], "p4ss");
    assert_eq!(json["url"], "/a?token=t0k3n");
    assert_eq!(json["key"], "***");
}

#[test]
fn the_message_that_a_driver_receives_is_already_hidden() {
    support::logger("none").info(json!({ "password": "p4ss" }));

    let messages = support::messages();

    assert_eq!(messages[0].value(), &json!({ "password": "***" }));
}

#[test]
fn the_keys_of_a_service_are_hidden_by_default() {
    support::logger("json").info(json!({
        "aws_secret_key": "s3cr3t",
        "private_key": "-----BEGIN",
        "stripe_access_key": "k3y",
        "cache_key": "users:7",
    }));

    let json = support::json();

    assert_eq!(json["aws_secret_key"], "***");
    assert_eq!(json["private_key"], "***");
    assert_eq!(json["stripe_access_key"], "***");
    assert_eq!(json["cache_key"], "users:7");
}
