//! The logs of a connection, and the interval of its pings.

#![allow(clippy::unwrap_used)]

use std::sync::Mutex;
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_logger::prelude::{Channel, Driver, DriverFactory, Level, Message};
use athenna_websocket::prelude::*;

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Memory(Channel);

impl Driver for Memory {
    fn transport(&self, message: &Message) {
        LINES.lock().unwrap().push(self.0.format(message, true));
    }
}

#[tokio::test]
async fn the_log_has_the_opening_and_the_end() {
    let _ = DriverFactory::create_driver("memory", Memory);

    Config::set(
        "logging.channels.request",
        Channel::new("memory").level(Level::Trace).formatter("json"),
    )
    .unwrap();
    WebSocket::route("/logged", async |_: Context, mut socket: Socket| {
        tokio::time::sleep(Duration::from_millis(60)).await;
        socket.close_with(4001, "over").await?;

        Ok(())
    });

    TestRequest::new()
        .get("/logged")
        .websocket()
        .await
        .assert_closed(4001)
        .await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    let lines: Vec<Value> = LINES
        .lock()
        .unwrap()
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|line: &Value| line.to_string().contains("/logged"))
        .collect();
    let entry = |at: usize| lines[at].get("message").unwrap_or(&lines[at]).clone();

    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(entry(0)["status"], 101);
    assert_eq!(entry(1)["method"], "WS");
    assert_eq!(entry(1)["status"], 4001);
    assert!(entry(1)["duration"].as_f64().unwrap() >= 60.0);
}

#[tokio::test]
async fn an_interval_of_zero_does_not_break_the_server() {
    WebSocket::route("/eager", async |_: Context, _: Socket| Ok(())).ping_interval(Duration::ZERO);

    let mut socket = TestRequest::new().get("/eager").websocket().await;

    while socket
        .receive()
        .await
        .is_ok_and(|message| message.is_some())
    {}

    // A busy computer may miss a ping of 1 ms, and a broken task would give 1011.
    assert_ne!(socket.close_code(), Some(1011));
}
