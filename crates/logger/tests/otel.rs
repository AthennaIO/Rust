//! The driver `otel`.

#![cfg(feature = "otel")]

use athenna_logger::OtelDriver;
use athenna_logger::prelude::*;
use opentelemetry::logs::{AnyValue, Severity};
use opentelemetry::trace::{SpanContext, SpanId, TraceContextExt, TraceFlags, TraceId, TraceState};
use opentelemetry::{Context, Key};
use opentelemetry_sdk::logs::{InMemoryLogExporter, SdkLoggerProvider};
use serde_json::json;

fn exporter() -> InMemoryLogExporter {
    let exporter = InMemoryLogExporter::default();
    let provider = SdkLoggerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();

    OtelDriver::set_provider(provider);

    exporter
}

fn attribute(record: &opentelemetry_sdk::logs::SdkLogRecord, name: &str) -> Option<AnyValue> {
    record
        .attributes_iter()
        .find(|(key, _)| key.as_str() == name)
        .map(|(_, value)| value.clone())
}

#[test]
fn each_log_is_a_log_of_opentelemetry() {
    let exporter = exporter();
    let log = Log::vanilla(Channel::otel().level(Level::Trace).formatter("json")).unwrap();

    log.success(json!({ "msg": "Order shipped", "id": 7, "token": "t0k3n" }));

    let logs = exporter.get_emitted_logs().unwrap();
    let record = &logs[0].record;

    assert_eq!(logs.len(), 1);
    assert_eq!(record.event_name(), Some("athenna.log"));
    assert_eq!(record.severity_number(), Some(Severity::Info2));
    assert_eq!(record.severity_text(), Some("SUCCESS"));
    assert_eq!(
        attribute(record, "athenna.log.level"),
        Some(AnyValue::from("success"))
    );
    assert_eq!(
        attribute(record, "athenna.log.stream"),
        Some(AnyValue::from("stdout"))
    );

    let Some(AnyValue::Map(body)) = record.body() else {
        panic!("the body is not a map: {:?}", record.body());
    };

    assert_eq!(
        body.get(&Key::from("msg")),
        Some(&AnyValue::from("Order shipped"))
    );
    assert_eq!(body.get(&Key::from("id")), Some(&AnyValue::Int(7)));
    assert_eq!(body.get(&Key::from("token")), Some(&AnyValue::from("***")));
}

#[test]
fn a_text_formatter_sends_a_text() {
    let exporter = exporter();

    Log::vanilla(Channel::otel().formatter("cli"))
        .unwrap()
        .error("It failed");

    let logs = exporter.get_emitted_logs().unwrap();

    assert_eq!(
        logs[0].record.body(),
        Some(&AnyValue::from("[  error  ] It failed"))
    );
    assert_eq!(logs[0].record.severity_number(), Some(Severity::Error));
    assert_eq!(
        attribute(&logs[0].record, "athenna.log.stream"),
        Some(AnyValue::from("stderr"))
    );
}

#[test]
fn the_colors_never_go_to_opentelemetry() {
    athenna_common::Color::set_enabled(true);

    let exporter = exporter();

    Log::vanilla(Channel::otel().formatter("cli"))
        .unwrap()
        .error("The ({yellow,bold} payment) failed");

    let logs = exporter.get_emitted_logs().unwrap();

    assert_eq!(
        logs[0].record.body(),
        Some(&AnyValue::from("[  error  ] The payment failed"))
    );
}

#[test]
fn without_a_provider_the_channel_writes_nothing() {
    Log::vanilla(Channel::otel())
        .unwrap()
        .info("Not sent anywhere");
}

#[test]
fn the_ids_of_the_trace_are_in_the_json_and_in_the_log() {
    let exporter = exporter();
    let span = SpanContext::new(
        TraceId::from_hex("4bf92f3577b34da6a3ce929d0e0e4736").unwrap(),
        SpanId::from_hex("00f067aa0ba902b7").unwrap(),
        TraceFlags::SAMPLED,
        true,
        TraceState::default(),
    );
    let _attached = Context::new().with_remote_span_context(span).attach();
    let message = Message::new(Level::Info, "Paid");

    assert_eq!(message.trace_id(), Some("4bf92f3577b34da6a3ce929d0e0e4736"));
    assert_eq!(message.span_id(), Some("00f067aa0ba902b7"));
    assert_eq!(
        message.to_json()["trace_id"],
        "4bf92f3577b34da6a3ce929d0e0e4736"
    );

    let request = RequestLog {
        method: "GET".into(),
        status: 200,
        ..RequestLog::default()
    };
    let line = Channel::console()
        .formatter("request")
        .as_json()
        .format(&Message::new(Level::Info, &request), true);

    assert!(
        line.contains(
            r#""trace_id":"4bf92f3577b34da6a3ce929d0e0e4736","span_id":"00f067aa0ba902b7""#
        ),
        "{line}"
    );

    Log::vanilla(Channel::otel()).unwrap().info("Paid");

    let logs = exporter.get_emitted_logs().unwrap();
    let context = logs[0].record.trace_context().unwrap();

    assert_eq!(
        context.trace_id.to_string(),
        "4bf92f3577b34da6a3ce929d0e0e4736"
    );
}
