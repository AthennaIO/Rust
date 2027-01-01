//! What each formatter writes.

mod support;

use athenna_common::Color;
use athenna_logger::prelude::*;
use serde_json::json;

#[test]
fn cli_writes_the_level_and_the_text() {
    support::logger("cli").info("Order shipped");

    assert_eq!(support::line(), "[  info  ] Order shipped");
}

#[test]
fn cli_writes_an_object_as_json() {
    support::logger("cli").warn(json!({ "id": 7, "status": "late" }));

    assert_eq!(support::line(), r#"[  warn  ] {"id":7,"status":"late"}"#);
}

#[test]
fn simple_writes_the_level_the_time_in_utc_and_the_pid() {
    support::logger("simple").error("It failed");

    let line = support::line();
    let pid = std::process::id();

    assert!(line.starts_with("[ERROR] - 20"), "{line}");
    assert!(line.ends_with(&format!(" - ({pid}) It failed")), "{line}");
    assert_eq!(
        line.len(),
        format!("[ERROR] - 2026-12-24 13:05:07 - ({pid}) It failed").len()
    );
}

#[test]
fn message_writes_the_emoji_the_pid_and_the_hostname() {
    let log = Log::vanilla(support::memory("message").custom_emoji("\u{1F680}")).unwrap();

    log.success("Deployed");

    let line = support::line();

    assert!(
        line.starts_with(&format!("\u{1F680} - ({}) - (", std::process::id())),
        "{line}"
    );
    assert!(line.ends_with("): Deployed"), "{line}");
}

#[test]
fn message_without_an_emoji_uses_the_one_of_the_level() {
    support::logger("message").fatal("Down");

    assert!(support::line().starts_with("\u{1F6D1} - ("));
}

#[test]
fn none_writes_the_text_and_without_parsers_writes_it_as_it_is() {
    support::logger("none").info("one\ntwo");
    Log::vanilla(support::memory("none").without_parsers())
        .unwrap()
        .info("one\ntwo");

    assert_eq!(support::lines(), ["one\\ntwo", "one\ntwo"]);
}

#[test]
fn a_new_line_cannot_write_a_false_log() {
    support::logger("simple").info("Paid\n[ERROR] - the database is down\r\u{7}");

    let line = support::line();

    assert!(!line.contains('\n') && !line.contains('\r'), "{line}");
    assert!(
        line.ends_with("Paid\\n[ERROR] - the database is down\\r\\u{7}"),
        "{line}"
    );
}

#[test]
fn json_writes_the_fields_of_the_log_at_the_top() {
    support::logger("json")
        .info(json!({ "msg": "MCP tool called", "id": 7, "body": { "name": "Ana" } }));

    let json = support::json();

    assert_eq!(json["level"], "info");
    assert_eq!(json["msg"], "MCP tool called");
    assert_eq!(json["id"], 7);
    assert_eq!(json["body"]["name"], "Ana");
    assert_eq!(json["pid"], std::process::id().to_string());
    assert!(
        json["date"]
            .as_str()
            .is_some_and(|date| date.ends_with('Z'))
    );
    assert!(json["timestamp"].as_u64().is_some());
    assert!(json["hostname"].is_string());
    assert!(json["trace_id"].is_null() && json["span_id"].is_null());
    assert!(
        json["location"]
            .as_str()
            .is_some_and(|line| line.starts_with("crates/logger/tests/formatters.rs:"))
    );
}

#[test]
fn json_keeps_the_order_of_node() {
    support::logger("json").info("Paid");

    let line = support::line();
    let keys = [
        "\"level\"",
        "\"msg\"",
        "\"date\"",
        "\"timestamp\"",
        "\"pid\"",
        "\"hostname\"",
        "\"trace_id\"",
        "\"span_id\"",
        "\"location\"",
    ];
    let places: Vec<usize> = keys.iter().filter_map(|key| line.find(key)).collect();

    assert_eq!(places.len(), keys.len(), "{line}");
    assert!(places.windows(2).all(|pair| pair[0] < pair[1]), "{line}");
}

#[test]
fn a_field_of_the_log_never_replaces_the_level_or_the_date() {
    support::logger("json").error(json!({
        "msg": "Failed",
        "level": "info",
        "date": "yesterday",
        "pid": "1",
        "hostname": "other",
        "trace_id": "false",
    }));

    let json = support::json();

    assert_eq!(json["level"], "error");
    assert_ne!(json["date"], "yesterday");
    assert_eq!(json["pid"], std::process::id().to_string());
    assert_ne!(json["hostname"], "other");
    assert!(json["trace_id"].is_null());
}

#[test]
fn json_starts_with_the_fields_of_create() {
    let log = support::logger("json").create(json!({ "namespace": "Orders", "level": "debug" }));

    log.info(json!({ "msg": "Shipped", "namespace": "Shipping" }));

    let line = support::line();
    let json: serde_json::Value = serde_json::from_str(&line).unwrap();

    assert!(line.starts_with(r#"{"namespace":"#), "{line}");
    assert_eq!(json["namespace"], "Shipping");
    assert_eq!(json["level"], "info");
}

#[test]
fn json_of_an_exception_has_its_message_and_help() {
    let error = athenna_common::Exception::new("the payment failed").help("Try again later.");

    support::logger("json").error(json!({ "msg": "Checkout failed", "error": error.to_log() }));

    let json = support::json();

    assert_eq!(json["error"]["message"], "the payment failed");
    assert_eq!(json["error"]["help"], "Try again later.");
}

#[test]
fn request_writes_the_method_the_status_the_path_and_the_duration() {
    let request = RequestLog {
        method: "GET".into(),
        url: "https://example.com/orders?page=2".into(),
        path: "/orders".into(),
        status: 404,
        duration: 3.6,
        ..RequestLog::default()
    };

    support::logger("request").info(&request);

    let line = support::line();

    assert!(line.starts_with(" GET  404  /orders - 20"), "{line}");
    assert!(line.ends_with("Z - 4ms"), "{line}");
}

#[test]
fn request_as_json_writes_the_request_the_response_and_the_metadata() {
    let request = RequestLog {
        method: "POST".into(),
        url: "https://example.com/orders".into(),
        path: "/orders".into(),
        status: 500,
        duration: 12.0,
        body: json!({ "name": "Ana" }),
        response_body: json!({ "message": "It failed" }),
        data: json!({ "user": 7 }),
        ..RequestLog::default()
    };

    Log::vanilla(support::memory("request").as_json())
        .unwrap()
        .error(&request);

    let json = support::json();

    assert_eq!(json["level"], "error");
    assert!(json.get("msg").is_none());
    assert_eq!(json["request"]["method"], "POST");
    assert_eq!(json["request"]["body"]["name"], "Ana");
    assert_eq!(json["response"]["body"]["message"], "It failed");
    assert_eq!(json["metadata"]["status"], "ERROR");
    assert_eq!(json["metadata"]["status_code"], 500);
    assert_eq!(json["metadata"]["duration"], "12ms");
    assert_eq!(json["metadata"]["path"], "/orders");
    assert_eq!(json["metadata"]["data"]["user"], 7);
}

#[test]
fn request_writes_a_text_as_it_is() {
    support::logger("request").info("The server started");

    assert_eq!(support::line(), "The server started");
}

#[test]
fn clean_removes_the_colors_and_the_console_keeps_them() {
    Color::set_enabled(true);

    let channel = Channel::console().formatter("cli");
    let message = Message::new(Level::Info, Color::red().paint("Paid"));

    assert!(channel.format(&message, false).contains('\u{1b}'));
    assert_eq!(channel.format(&message, true), "[  info  ] Paid");
    assert_eq!(
        channel.clone().clean().format(&message, false),
        "[  info  ] Paid"
    );
}

struct Upper;

impl Formatter for Upper {
    fn format(&self, message: &Message, config: &FormatterConfig) -> String {
        config.clean(message.text().to_uppercase())
    }
}

#[test]
fn a_formatter_of_the_project_is_used_by_its_name() {
    FormatterFactory::create_formatter("upper", Upper).unwrap();

    support::logger("upper").info("Paid");

    assert_eq!(support::line(), "PAID");
    assert!(FormatterFactory::available_formatters().contains(&"upper".to_string()));
    assert_eq!(
        FormatterFactory::create_formatter("upper", Upper),
        Err(LoggerError::FormatterExist {
            name: "upper".into()
        })
    );
}

struct Broken;

impl Formatter for Broken {
    #[allow(clippy::panic)]
    fn format(&self, _: &Message, _: &FormatterConfig) -> String {
        panic!("the formatter is broken")
    }
}

#[test]
fn a_formatter_that_panics_writes_the_log_as_it_is() {
    FormatterFactory::create_formatter("broken", Broken).unwrap();

    support::logger("broken").info("Paid");

    assert_eq!(support::line(), "Paid (the formatter `broken` panicked)");
}

#[test]
fn a_formatter_that_does_not_exist_is_an_error() {
    let error = Log::vanilla(Channel::console().formatter("pretty")).unwrap_err();

    assert_eq!(
        error,
        LoggerError::NotFoundFormatter {
            name: "pretty".into()
        }
    );
    assert!(FormatterFactory::fabricate("pretty").is_err());
}

#[test]
fn the_formatters_of_the_framework_are_listed() {
    let formatters = FormatterFactory::available_formatters();

    assert_eq!(
        formatters,
        ["cli", "json", "message", "none", "request", "simple"]
    );
}

#[test]
fn a_text_paints_its_parts_as_color_apply_of_node() {
    athenna_common::Color::set_enabled(true);

    let channel = Channel::console().formatter("none");
    let message = Message::new(Level::Info, "hello ({yellow,bold} world!)");

    assert!(channel.format(&message, false).contains('\u{1b}'));
    assert_eq!(channel.format(&message, true), "hello world!");

    let json = Channel::console().formatter("json").format(&message, true);

    assert!(json.contains(r#""msg":"hello world!""#), "{json}");
}

#[test]
fn an_object_is_never_painted() {
    support::logger("json").info(json!({ "msg": "hello ({yellow} world!)" }));

    assert_eq!(support::json()["msg"], "hello ({yellow} world!)");
}

#[test]
fn only_the_colors_of_a_text_go_to_the_terminal() {
    let channel = Channel::console().formatter("none");
    let message = Message::new(
        Level::Info,
        "ok \u{1b}[1;33mpaid\u{1b}[0m \u{1b}[1A\u{1b}[2K\u{1b}]0;title\u{7}",
    );

    assert_eq!(
        channel.format(&message, false),
        "ok \u{1b}[1;33mpaid\u{1b}[0m \\u{1b}[1A\\u{1b}[2K\\u{1b}]0;title\\u{7}"
    );
}
