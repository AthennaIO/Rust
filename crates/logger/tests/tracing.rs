//! The layer of `tracing`: the fields of the spans, and the events of the other crates.

mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use athenna_config::Config;
use athenna_ioc::prelude::Provider;
use athenna_logger::prelude::*;
use athenna_logger::{LogLayer, LoggerProvider};
use serde_json::json;
use tracing_subscriber::layer::SubscriberExt;

#[allow(clippy::unwrap_used)]
fn configure(channels: Vec<(&str, Channel)>) {
    Config::set("logging.channels", Logging::channels(channels)).unwrap();
}

#[allow(clippy::unwrap_used)]
fn install() {
    let subscriber = tracing_subscriber::registry().with(LogLayer);

    tracing::subscriber::set_global_default(subscriber).unwrap();
}

#[test]
fn a_log_inside_a_span_has_its_fields_in_context() {
    install();
    configure(vec![("stack", support::memory("json"))]);

    let request = tracing::info_span!("request", id = "4bf9", method = "POST");
    let inside = request.enter();
    let task = tracing::info_span!("task", name = "send", tries = 2);
    let in_task = task.enter();

    Log::info(json!({ "msg": "Sent", "id": 7 }));

    drop(in_task);
    drop(inside);
    Log::info("Outside");

    let lines = support::lines();
    let inside: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    let outside: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();

    assert_eq!(
        inside["context"],
        json!({ "id": "4bf9", "method": "POST", "name": "send", "tries": 2 })
    );
    assert_eq!(inside["id"], 7);
    assert!(outside.get("context").is_none());
}

#[test]
fn a_span_never_has_the_fields_of_one_that_closed() {
    install();
    configure(vec![("stack", support::memory("json"))]);

    let long = "a".repeat(5000);

    tracing::info_span!(
        "request",
        id = "first",
        plan = "gold",
        tries = 2,
        paid = true
    )
    .in_scope(|| Log::info("First"));
    tracing::info_span!("request", path = long.as_str()).in_scope(|| Log::info("Long"));

    // More at the same time than what stays for the next ones.
    let open: Vec<_> = (0..40)
        .map(|number| tracing::info_span!(parent: None, "request", number))
        .collect();

    for span in open {
        span.in_scope(|| Log::info("Many"));
    }

    tracing::info_span!("request").in_scope(|| Log::info("Empty"));
    tracing::info_span!("request", id = "last").in_scope(|| Log::info("Last"));

    let contexts: Vec<serde_json::Value> = support::lines()
        .iter()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()["context"].clone())
        .collect();

    assert_eq!(
        contexts[0],
        json!({ "id": "first", "plan": "gold", "tries": 2, "paid": true })
    );
    assert_eq!(contexts[1], json!({ "path": long }));

    for (number, context) in contexts[2..42].iter().enumerate() {
        assert_eq!(*context, json!({ "number": number }));
    }

    assert!(contexts[42].is_null(), "{}", contexts[42]);
    assert_eq!(contexts[43], json!({ "id": "last" }));
}

#[test]
fn a_field_recorded_later_is_in_context() {
    install();
    configure(vec![("stack", support::memory("json"))]);

    let request = tracing::info_span!("request", status = tracing::field::Empty);

    request.record("status", 201);
    request.in_scope(|| Log::info("Created"));

    assert_eq!(support::json()["context"]["status"], 201);
}

#[test]
fn the_fields_of_a_span_are_hidden() {
    install();
    configure(vec![("stack", support::memory("json"))]);

    tracing::info_span!("request", authorization = "Bearer t0k3n").in_scope(|| Log::info("Paid"));

    assert_eq!(support::json()["context"]["authorization"], "***");
}

#[test]
fn an_event_of_another_crate_goes_to_the_default_channel_at_its_level() {
    install();
    configure(vec![("stack", support::memory("json"))]);

    tracing::info_span!("request", id = "4bf9").in_scope(|| {
        tracing::warn!(target: "sqlx::query", rows = 3, "slow statement");
    });

    let json = support::json();

    assert_eq!(json["level"], "warn");
    assert_eq!(json["msg"], "slow statement");
    assert_eq!(json["rows"], 3);
    assert_eq!(json["target"], "sqlx::query");
    assert_eq!(json["context"]["id"], "4bf9");
}

#[test]
fn log_level_filters_the_events_of_the_other_crates() {
    install();
    configure(vec![("stack", support::memory("cli"))]);
    Config::set("logging.level", "info,sqlx=warn").unwrap();

    tracing::trace!(target: "hyper::proto", "not written: below info");
    tracing::info!(target: "sqlx::query", "not written: below warn for sqlx");
    tracing::warn!(target: "sqlx::query", "written");
    tracing::info!(target: "reqwest", "written too");

    assert_eq!(
        support::lines(),
        ["[  warn  ] written", "[  info  ] written too"]
    );
}

#[test]
fn a_log_of_log_inside_a_span_keeps_the_span_with_a_higher_log_level() {
    install();
    configure(vec![("stack", support::memory("json"))]);
    Config::set("logging.level", "warn").unwrap();

    tracing::info_span!("request", id = "4bf9").in_scope(|| Log::info("Paid"));

    assert_eq!(support::json()["context"]["id"], "4bf9");
}

#[test]
fn a_level_of_log_level_that_does_not_exist_is_an_error() {
    Config::set("logging.level", "warning").unwrap();

    let error = block_on(LoggerProvider.register());

    assert!(error.is_err());
}

#[allow(clippy::unwrap_used)]
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

/// A server that answers 200 to each request, and counts them.
#[allow(clippy::unwrap_used)]
fn server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&count);

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut length = 0;

            loop {
                let mut line = String::new();

                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }

                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap_or(0);
                }
            }

            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);

            counted.fetch_add(1, Ordering::SeqCst);

            let mut stream = reader.into_inner();
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok");
        }
    });

    (format!("http://{address}/hook"), count)
}

#[cfg(feature = "slack")]
#[test]
fn a_log_to_a_webhook_is_sent_once_with_every_event_on() {
    install();

    let (url, count) = server();

    configure(vec![
        ("stack", Channel::stack(["memory", "slack"])),
        ("memory", support::memory("cli")),
        ("slack", Channel::slack(url).level(Level::Trace)),
    ]);
    Config::set("logging.level", "trace").unwrap();

    Log::info("Once");
    Log::flush();
    std::thread::sleep(std::time::Duration::from_millis(200));

    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_eq!(support::lines(), ["[  info  ] Once"]);
}

#[test]
fn the_provider_installs_the_layer_and_the_added_layers() {
    configure(vec![("stack", support::memory("json"))]);

    let seen = Arc::new(AtomicUsize::new(0));

    Log::add_layer(Counter(Arc::clone(&seen)));
    block_on(LoggerProvider.boot()).unwrap();

    tracing::info_span!("request", id = "4bf9").in_scope(|| {
        Log::info("Paid");
        tracing::info!(target: "sqlx", "an event");
    });

    let lines = support::lines();

    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[0].contains(r#""context":{"id":"4bf9"}"#),
        "{}",
        lines[0]
    );
    assert_eq!(seen.load(Ordering::SeqCst), 1);
}

/// Counts the events that reach it.
struct Counter(Arc<AtomicUsize>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Counter {
    fn on_event(&self, _: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn the_request_formatter_has_the_context_of_the_spans() {
    install();

    let request = RequestLog {
        method: "GET".into(),
        path: "/orders".into(),
        status: 200,
        ..RequestLog::default()
    };

    tracing::info_span!("request", id = "4bf9").in_scope(|| {
        Log::vanilla(support::memory("request").as_json())
            .unwrap()
            .info(&request)
    });

    assert_eq!(support::json()["context"], json!({ "id": "4bf9" }));
}

#[test]
fn a_span_of_debug_of_another_crate_passes_only_with_its_level() {
    install();
    configure(vec![("stack", support::memory("json"))]);

    tracing::trace_span!(target: "h2", "frame", stream = 3).in_scope(|| Log::info("Without"));
    Config::set("logging.level", "info,h2=trace").unwrap();
    tracing::trace_span!(target: "h2", "frame", stream = 3).in_scope(|| Log::info("With"));

    let lines = support::lines();
    let without: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    let with: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();

    assert!(without.get("context").is_none(), "{without}");
    assert_eq!(with["context"]["stream"], 3);
}

#[test]
fn the_added_layers_receive_only_what_passes_log_level() {
    configure(vec![("stack", Channel::null())]);

    let seen = Arc::new(AtomicUsize::new(0));

    Log::add_layer(Counter(Arc::clone(&seen)));
    block_on(LoggerProvider.boot()).unwrap();

    tracing::debug!(target: "sqlx", "below info");
    tracing::info!(target: "sqlx", "info");
    Config::set("logging.level", "debug").unwrap();
    tracing::debug!(target: "sqlx", "debug now passes");

    assert_eq!(seen.load(Ordering::SeqCst), 2);
}

#[test]
fn an_event_inside_a_driver_is_not_logged_again() {
    struct Noisy;

    impl Driver for Noisy {
        fn transport(&self, message: &Message) {
            tracing::info!(target: "hyper", "sending {}", message.text());
        }
    }

    install();
    DriverFactory::create_driver("noisy", |_| Noisy).unwrap();
    configure(vec![
        ("stack", Channel::stack(["noisy", "memory"])),
        ("noisy", Channel::new("noisy")),
        ("memory", support::memory("cli")),
    ]);

    Log::info("once");
    tracing::warn!(target: "sqlx", "an event of a crate, also once");

    assert_eq!(
        support::lines(),
        [
            "[  info  ] once",
            "[  warn  ] an event of a crate, also once"
        ]
    );
}

#[test]
fn a_log_of_the_crate_log_goes_to_the_default_channel() {
    configure(vec![("stack", support::memory("json"))]);
    block_on(LoggerProvider.boot()).unwrap();

    log::warn!(target: "rustls", "the certificate expires in {} days", 7);

    let json = support::json();

    assert_eq!(json["level"], "warn");
    assert_eq!(json["msg"], "the certificate expires in 7 days");
    assert_eq!(json["target"], "rustls");
    assert!(
        json["location"]
            .as_str()
            .is_some_and(|line| line.starts_with("crates/logger/tests/tracing.rs:")),
        "{json}"
    );
    assert!(
        json.get("log.target").is_none() && json.get("log.file").is_none(),
        "{json}"
    );
}

#[test]
fn the_provider_without_added_layers_writes_every_level_of_log_level() {
    configure(vec![("stack", support::memory("cli"))]);
    Config::set("logging.level", "trace").unwrap();
    block_on(LoggerProvider.boot()).unwrap();

    tracing::trace!(target: "sqlx", "trace");
    tracing::info!(target: "sqlx", "info");

    assert_eq!(support::lines(), ["[  trace  ] trace", "[  info  ] info"]);
}

#[test]
fn an_event_of_another_crate_is_never_painted() {
    athenna_common::Color::set_enabled(true);
    install();
    configure(vec![("stack", support::memory("none"))]);

    tracing::info!(target: "sqlx", "{}", "run ({yellow} x)");

    assert_eq!(support::messages()[0].value(), &json!("run ({yellow} x)"));
}

#[test]
fn log_level_chooses_the_level_of_each_crate_of_log() {
    configure(vec![("stack", support::memory("cli"))]);
    Config::set("logging.level", "info,rustls=error").unwrap();
    block_on(LoggerProvider.boot()).unwrap();

    log::warn!(target: "rustls", "hidden by its level");
    log::error!(target: "rustls", "written");
    log::warn!(target: "reqwest", "written too");

    assert_eq!(
        support::lines(),
        ["[  error  ] written", "[  warn  ] written too"]
    );
}

#[test]
fn a_thread_sees_a_change_of_the_configuration_made_by_another() {
    install();
    configure(vec![("stack", support::memory("cli"))]);

    let (ready, wait_ready) = std::sync::mpsc::channel();
    let (go, wait_go) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        // The thread keeps its copy, with `info`.
        tracing::debug!(target: "sqlx", "hidden by info");
        ready.send(()).unwrap();
        wait_go.recv().unwrap();
        tracing::debug!(target: "sqlx", "written with debug");
    });

    wait_ready.recv().unwrap();
    Config::set("logging.level", "debug").unwrap();
    go.send(()).unwrap();
    writer.join().unwrap();

    assert_eq!(support::lines(), ["[  debug  ] written with debug"]);
}
