//! The fake service, as the tests of a project use it. Each test has hosts of its own, as
//! the fake is one for the whole program.

#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_websocket::WebSocketFake;
use athenna_websocket::prelude::*;

fn is_start(text: &str) -> bool {
    text.contains("start")
}

#[tokio::test]
async fn the_fake_answers_records_and_goes_away() {
    let fake: WebSocketFake = WebSocket::fake()
        .with("list.test/*", [json!({ "n": 1 }), json!({ "n": 2 })])
        .with("no.test", 403)
        .with("talk.test", |mut socket: Socket| async move {
            while let Some(message) = socket.receive().await? {
                socket.send(message.text()?.to_uppercase()).await?;
            }

            Ok(())
        });

    list(fake).await;
    talk().await;

    let refused = WebSocket::connect("wss://no.test").await.unwrap_err();

    assert!(matches!(
        refused,
        WebSocketError::Refused { status: 403, .. }
    ));
    assert_eq!(fake.connections().len(), 3);

    athenna_common::__private::restore_fakes();
    assert!(fake.connections().is_empty(), "restore_all turns it off");

    let real = WebSocket::connect("ws://127.0.0.1:1/list.test/").await;

    assert!(matches!(real, Err(WebSocketError::Connection { .. })));
}

async fn list(fake: WebSocketFake) {
    let mut socket = WebSocket::connect("wss://list.test/live")
        .query("token", "s3cret")
        .protocols(["v1"])
        .await
        .unwrap();

    socket.send("start").await.unwrap();
    for n in 1..=2 {
        let value: Value = socket.receive().await.unwrap().unwrap().json().unwrap();

        assert_eq!(value["n"], n);
    }

    let connections = fake.connections();

    assert_eq!(socket.protocol(), Some("v1"));
    assert_eq!(connections[0].url(), "wss://list.test/live?token=s3cret");
    assert!(!format!("{connections:?}").contains("s3cret"));
    fake.assert_sent(|message| message.text().is_ok_and(is_start));
    fake.assert_sent_count(1);

    socket.close().await.unwrap();
    assert_eq!(socket.close_code(), Some(1000));
}

async fn talk() {
    let mut socket = WebSocket::connect("wss://talk.test").await.unwrap();

    socket.send("hi").await.unwrap();

    let answer = socket.receive().await.unwrap().unwrap();

    assert_eq!(answer.text().unwrap(), "HI");
    assert_eq!(format!("{answer:?}"), "Text(2 bytes)");
}
