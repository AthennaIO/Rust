//! The drivers `slack`, `discord` and `telegram`.

#![cfg(all(feature = "slack", feature = "discord", feature = "telegram"))]

use std::process::{Command, Stdio};

use athenna_common::{Body, HttpClient};
use athenna_config::{Env, env};
use athenna_logger::prelude::*;
use serde_json::{Value, json};

fn body(request: &athenna_common::ClientRequest) -> Value {
    match &request.body {
        Some(Body::Json(json)) => json.clone(),
        _ => Value::Null,
    }
}

#[test]
fn slack_posts_the_text_of_the_log() {
    let http = HttpClient::fake().with("hooks.slack.com", 200);
    let log = Log::vanilla(
        Channel::slack("https://hooks.slack.com/services/T0/B0/x".into()).formatter("cli"),
    )
    .unwrap();

    log.error("The payment failed");
    Log::flush();

    let sent = http.sent();

    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].url, "https://hooks.slack.com/services/T0/B0/x");
    assert_eq!(
        body(&sent[0]),
        json!({ "text": "[  error  ] The payment failed" })
    );
}

#[test]
fn the_colors_never_go_to_a_webhook() {
    athenna_common::Color::set_enabled(true);

    let http = HttpClient::fake().with("hooks.slack.com", 200);

    Log::vanilla(
        Channel::slack("https://hooks.slack.com/services/T0/B0/x".into()).formatter("cli"),
    )
    .unwrap()
    .error("The ({yellow,bold} payment) failed");
    Log::flush();

    assert_eq!(
        body(&http.sent()[0]),
        json!({ "text": "[  error  ] The payment failed" })
    );
}

#[test]
fn slack_sends_the_blocks_of_a_log() {
    let http = HttpClient::fake().with("hooks.slack.com", 200);
    let blocks = json!([{ "type": "section", "text": { "type": "mrkdwn", "text": "*Paid*" } }]);

    Log::vanilla(Channel::slack(
        "https://hooks.slack.com/services/T0/B0/x".into(),
    ))
    .unwrap()
    .info(json!({ "text": "Paid", "blocks": blocks }));
    Log::flush();

    assert_eq!(
        body(&http.sent()[0]),
        json!({ "text": "Paid", "blocks": blocks })
    );
}

#[test]
fn discord_posts_the_content_and_the_username() {
    let http = HttpClient::fake().with("discord.com", 204);

    Log::vanilla(
        Channel::discord("https://discord.com/api/webhooks/1/x".into()).username("Athenna"),
    )
    .unwrap()
    .warn("The stock is low");
    Log::flush();

    assert_eq!(
        body(&http.sent()[0]),
        json!({ "content": "The stock is low", "username": "Athenna" })
    );
}

#[test]
fn telegram_sends_the_message_to_the_chat() {
    let http = HttpClient::fake().with("api.telegram.org", json!({ "ok": true }));

    Log::vanilla(Channel::telegram("123:abc".into(), "-100200".into()).parse_mode("HTML"))
        .unwrap()
        .info("Deployed");
    Log::flush();

    let sent = http.sent();

    assert_eq!(
        sent[0].url,
        "https://api.telegram.org/bot123:abc/sendMessage"
    );
    assert_eq!(
        body(&sent[0]),
        json!({ "chat_id": "-100200", "text": "Deployed", "parse_mode": "HTML" })
    );
}

#[test]
fn the_level_of_the_channel_is_checked_before_sending() {
    let http = HttpClient::fake().with("hooks.slack.com", 200);
    let log = Log::vanilla(
        Channel::slack("https://hooks.slack.com/services/T0/B0/x".into()).level(Level::Error),
    )
    .unwrap();

    log.info("Not sent");
    Log::flush();

    http.assert_nothing_sent();
}

#[test]
fn a_channel_without_its_url_is_an_error() {
    let mut channel = Channel::slack("https://hooks.slack.com/services/T0/B0/x".into());

    channel.url = None;

    assert_eq!(
        Log::vanilla(channel).unwrap_err(),
        LoggerError::MissingOption {
            driver: "slack".into(),
            option: "url"
        }
    );
}

#[test]
fn an_empty_variable_of_env_is_no_option() {
    Env::set("SLACK_URL", "");
    Env::set("TELEGRAM_TOKEN", "");

    assert_eq!(
        Log::vanilla(Channel::slack(env("SLACK_URL", ""))).unwrap_err(),
        LoggerError::MissingOption {
            driver: "slack".into(),
            option: "url"
        }
    );
    assert_eq!(
        Log::vanilla(Channel::telegram(env("TELEGRAM_TOKEN", ""), "1".into())).unwrap_err(),
        LoggerError::MissingOption {
            driver: "telegram".into(),
            option: "token"
        }
    );
    assert_eq!(
        Log::vanilla(Channel::telegram("123:abc".into(), String::new())).unwrap_err(),
        LoggerError::MissingOption {
            driver: "telegram".into(),
            option: "chat_id"
        }
    );
}

#[test]
fn a_failed_webhook_never_stops_the_application_nor_writes_its_secret() {
    if std::env::var_os("ATHENNA_CHILD").is_some() {
        let _http = HttpClient::fake()
            .with("api.telegram.org", HttpClient::response().status(401))
            .with("hooks.slack.com", HttpClient::failed_connection());

        Log::vanilla(Channel::telegram("123:s3cr3t-token".into(), "1".into()))
            .unwrap()
            .error("Down");
        Log::vanilla(Channel::slack(
            "https://hooks.slack.com/services/T0/B0/s3cr3t-url".into(),
        ))
        .unwrap()
        .error("Down");
        Log::flush();
        eprintln!("the child finished");

        return;
    }

    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_failed_webhook_never_stops_the_application_nor_writes_its_secret",
            "--nocapture",
        ])
        .env("ATHENNA_CHILD", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(stderr.contains("the child finished"), "{stderr}");
    assert!(
        stderr.contains(
            "athenna-logger: the driver `telegram` could not send a log: the status was 401"
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains("athenna-logger: the driver `slack` could not send a log: ECONNREFUSED"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("s3cr3t") && !stdout.contains("s3cr3t"),
        "{stderr}"
    );
}
