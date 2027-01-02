//! What a browser that does not follow the rules gets, message by message.

#![allow(clippy::unwrap_used, missing_docs)]

use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_websocket::prelude::*;

#[path = "support/handler.rs"]
mod handler;

use handler::{keep_errors, was_reported};

const KEY: &str = "base64:MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE=";

struct Browser {
    socket: TestSocket,
    id: String,
}

impl Browser {
    async fn open() -> Self {
        let mut socket = TestRequest::new()
            .get("/websocket/app/key")
            .websocket()
            .await;
        let established = next(&mut socket).await;

        assert_eq!(established["event"], "pusher:connection_established");

        let id = established["data"]["socket_id"]
            .as_str()
            .unwrap()
            .to_string();

        Self { socket, id }
    }

    async fn auth(&self, path: &str) -> Value {
        let response = TestRequest::new()
            .post(&format!("/websocket/channels/{path}"))
            .body(json!({ "socket_id": self.id }))
            .await;

        response.assert_status_code(200);
        response.json()
    }

    async fn subscribe(&mut self, channel: &str, grant: &Value) -> Value {
        let mut data = grant.clone();

        data["channel"] = channel.into();
        self.send(json!({ "event": "pusher:subscribe", "data": data }))
            .await;
        next(&mut self.socket).await
    }

    async fn send(&self, message: Value) {
        self.socket.send(message).await.unwrap();
    }
}

async fn next(socket: &mut TestSocket) -> Value {
    let message = tokio::time::timeout(Duration::from_secs(5), socket.receive())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let mut message: Value = message.json().unwrap();

    // Pusher writes the data as a text.
    message["data"] = serde_json::from_str(message["data"].as_str().unwrap()).unwrap();
    message
}

fn setup() {
    Env::set("APP_KEY", KEY);
    keep_errors();
    WebSocket::channel("orders.:id", async |_: Context| Ok(true)).whispers();
    WebSocket::presence("rooms.:id", async |_: Context| Ok(Some(Member::new(1, ()))));
    WebSocket::public("news");
}

#[tokio::test]
async fn a_signature_is_of_one_connection_one_channel_and_its_data() {
    setup();

    let mut first = Browser::open().await;
    let mut second = Browser::open().await;
    let grant = first.auth("orders/7").await;
    let member = first.auth("rooms/3").await;
    let mut changed = member.clone();

    changed["channel_data"] = member["channel_data"]
        .as_str()
        .unwrap()
        .replace('1', "2")
        .into();

    let none = json!({ "auth": "" });
    let refused = [
        second.subscribe("private-orders.7", &grant).await,
        first.subscribe("private-orders.8", &grant).await,
        first.subscribe("presence-rooms.3", &changed).await,
        first.subscribe("private-orders.7", &none).await,
        first
            .subscribe("private-orders.7", &json!({ "auth": "99999999999:aa" }))
            .await,
        // A private channel does not open as a public one, nor one that nobody declared.
        first.subscribe("orders.7", &none).await,
        first.subscribe("private-other.7", &grant).await,
        first.subscribe("private-orders.7.8", &grant).await,
    ];

    for answer in refused {
        assert_eq!(answer["event"], "pusher:subscription_error", "{answer}");
        assert_eq!(answer["data"]["status"], 403);
    }

    assert!(was_reported("The signature of the channel is not valid").await);

    let allowed = first.subscribe("private-orders.7", &grant).await;

    assert_eq!(allowed["event"], "pusher_internal:subscription_succeeded");
    assert_eq!(allowed["data"], json!({}));

    let allowed = first.subscribe("presence-rooms.3", &member).await;

    assert_eq!(allowed["data"]["presence"]["count"], 1);
}

#[tokio::test]
async fn only_who_is_in_the_channel_sends_in_it() {
    setup();

    let mut browser = Browser::open().await;
    let whisper = json!({ "event": "client-typing", "channel": "private-orders.7", "data": {} });

    browser.send(whisper.clone()).await;

    let answer = next(&mut browser.socket).await;

    assert_eq!(answer["event"], "athenna:reply");
    assert_eq!(answer["data"]["error"]["code"], "E_CHANNEL_NOT_JOINED");

    let grant = browser.auth("orders/7").await;

    browser.subscribe("private-orders.7", &grant).await;
    browser
        .send(json!({ "event": "pusher:unsubscribe", "data": { "channel": "private-orders.7" } }))
        .await;
    browser.send(whisper).await;

    let answer = next(&mut browser.socket).await;

    assert_eq!(answer["data"]["error"]["code"], "E_CHANNEL_NOT_JOINED");
}

#[tokio::test]
async fn a_public_channel_only_receives() {
    setup();

    let mut browser = Browser::open().await;

    browser.subscribe("news", &json!({})).await;
    browser
        .send(json!({ "event": "client-rain", "channel": "news", "data": {} }))
        .await;

    let answer = next(&mut browser.socket).await;

    assert_eq!(answer["data"]["error"]["code"], "E_CHANNEL_EVENT");
}

#[tokio::test]
async fn a_ping_has_an_answer_and_too_many_messages_are_dropped() {
    setup();
    Config::set("websocket.max_messages_per_second", 3).unwrap();

    let mut browser = Browser::open().await;

    for _ in 0..6 {
        browser
            .send(json!({ "event": "pusher:ping", "data": {} }))
            .await;
    }

    for _ in 0..3 {
        assert_eq!(next(&mut browser.socket).await["event"], "pusher:pong");
    }

    let error = next(&mut browser.socket).await;

    assert_eq!(error["event"], "pusher:error");
    assert_eq!(error["data"]["code"], 4301);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    browser
        .send(json!({ "event": "pusher:ping", "data": {} }))
        .await;
    assert_eq!(next(&mut browser.socket).await["event"], "pusher:pong");
}

#[tokio::test]
async fn a_connection_enters_a_limited_number_of_channels() {
    setup();
    Config::set("websocket.max_channels", 1).unwrap();

    let mut browser = Browser::open().await;
    let first = browser.auth("orders/1").await;
    let second = browser.auth("orders/2").await;

    browser.subscribe("private-orders.1", &first).await;

    let refused = browser.subscribe("private-orders.2", &second).await;

    assert_eq!(refused["event"], "pusher:subscription_error");
    // The same channel again is not one more.
    let again = browser.subscribe("private-orders.1", &first).await;

    assert_eq!(again["event"], "pusher_internal:subscription_succeeded");
}

#[tokio::test]
async fn who_does_not_read_is_closed_and_does_not_hold_the_others() {
    setup();

    let mut slow = Browser::open().await;

    slow.subscribe("news", &json!({})).await;

    let text = "x".repeat(16 * 1024);

    for _ in 0..2000 {
        tokio::time::timeout(
            Duration::from_secs(1),
            WebSocket::to("news").send("big", &text),
        )
        .await
        .unwrap()
        .unwrap();
        tokio::task::yield_now().await;
    }

    assert!(was_reported("did not read the messages").await);

    while slow.socket.receive().await.unwrap().is_some() {}

    assert_eq!(slow.socket.close_code(), Some(4200));
}

#[tokio::test]
async fn a_request_to_enter_needs_a_valid_socket_id() {
    setup();

    for wrong in ["", "1", "1.2:private-other", "a.b"] {
        TestRequest::new()
            .post("/websocket/channels/orders/7")
            .body(json!({ "socket_id": wrong }))
            .await
            .assert_status_code(400);
    }

    TestRequest::new()
        .post("/websocket/channels/orders/7.8")
        .body(json!({ "socket_id": "1.2" }))
        .await
        .assert_status_code(404);
}
