//! What is sent and received, and its limits.

#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use std::time::Duration;

use athenna_common::prelude::*;
use athenna_websocket::prelude::*;
use futures_util::SinkExt;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::{Data, OpCode};
use tokio_tungstenite::tungstenite::protocol::frame::{Frame as Raw, FrameHeader};

use support::{SOON, close_code, connect, echo, open, tcp};

#[tokio::test]
async fn sends_and_receives_json_texts_and_bytes() {
    let (mut socket, _server) = open(echo).await;

    socket.send(json!({ "type": "start" })).await.unwrap();
    socket.send("a \"plain\" text").await.unwrap();
    socket.send_bytes([0, 159, 146, 150]).await.unwrap();

    let value: Value = socket.receive().await.unwrap().unwrap().json().unwrap();
    let text = socket.receive().await.unwrap().unwrap();
    let bytes = socket.receive().await.unwrap().unwrap();

    assert_eq!(value, json!({ "type": "start" }));
    assert!(text.is_text());
    assert_eq!(text.text().unwrap(), "a \"plain\" text");
    assert!(!bytes.is_text());
    assert_eq!(bytes.bytes(), [0, 159, 146, 150]);
    assert!(bytes.text().is_err());
}

#[tokio::test]
async fn a_message_over_the_limit_closes_with_1009() {
    let (address, server) = tcp(async |stream| {
        let mut server = accept_async(stream).await.unwrap();

        server.send(Frame::text("x".repeat(100))).await.unwrap();
        server.send(Frame::text("x".repeat(101))).await.unwrap();
        close_code(server).await
    })
    .await;
    let mut socket = connect(address).max_message_size(100).await.unwrap();

    assert!(socket.receive().await.unwrap().is_some());
    assert_eq!(
        socket.receive().await,
        Err(WebSocketError::MessageTooBig { limit: 100 })
    );
    assert_eq!(server.await.unwrap(), Some(1009));
}

#[tokio::test]
async fn a_text_that_is_not_utf8_closes_with_1007() {
    let (mut socket, server) = open(async |mut server| {
        let header = FrameHeader {
            opcode: OpCode::Data(Data::Text),
            ..FrameHeader::default()
        };
        let frame = Raw::from_payload(header, vec![0xff, 0xfe].into());

        server.send(Frame::Frame(frame)).await.unwrap();
        close_code(server).await
    })
    .await;

    assert!(matches!(
        socket.receive().await,
        Err(WebSocketError::InvalidMessage { .. })
    ));
    assert_eq!(server.await.unwrap(), Some(1007));
}

#[tokio::test]
async fn a_wait_that_is_dropped_loses_no_message() {
    let (mut socket, _server) = open(async |mut server| {
        for index in 0..200 {
            server.send(Frame::text(index.to_string())).await.unwrap();
            if index % 10 == 0 {
                sleep(Duration::from_millis(2)).await;
            }
        }
        close_code(server).await
    })
    .await;
    let mut received = Vec::new();

    while received.len() < 200 {
        tokio::select! {
            biased;
            () = tokio::task::yield_now() => {}
            message = socket.receive() => {
                received.push(message.unwrap().unwrap().text().unwrap().to_string());
            }
        }
        if let Ok(message) = timeout(Duration::from_micros(200), socket.receive()).await {
            received.push(message.unwrap().unwrap().text().unwrap().to_string());
        }
    }

    let expected: Vec<String> = (0..200).map(|index| index.to_string()).collect();

    assert_eq!(received, expected);
}

#[tokio::test]
async fn a_slow_service_holds_who_sends() {
    let (socket, _server) = open(async |server| {
        sleep(SOON * 2).await;
        drop(server);
    })
    .await;
    let piece = vec![0; 1024 * 1024];
    let mut sent = 0;

    while timeout(Duration::from_millis(200), socket.send_bytes(piece.clone()))
        .await
        .is_ok()
    {
        sent += 1;
        assert!(sent < 60, "the memory grows without a limit");
    }

    assert!(sent >= 16);
}
