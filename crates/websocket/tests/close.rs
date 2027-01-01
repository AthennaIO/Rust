//! How each side closes a connection.

#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use std::time::Duration;

use athenna_websocket::prelude::*;
use futures_util::{SinkExt, StreamExt};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::tungstenite::Utf8Bytes;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use support::{SOON, close_code, echo, open};

#[tokio::test]
async fn a_close_of_the_service_ends_the_messages_with_its_code() {
    let (mut socket, server) = open(async |mut server| {
        server.send(Frame::text("last")).await.unwrap();
        server
            .close(Some(CloseFrame {
                code: CloseCode::from(4001),
                reason: "expired".into(),
            }))
            .await
            .unwrap();
        close_code(server).await
    })
    .await;

    assert_eq!(socket.close_code(), None);
    assert!(socket.receive().await.unwrap().is_some());
    assert!(socket.receive().await.unwrap().is_none());
    assert_eq!(socket.close_code(), Some(4001));
    assert_eq!(socket.close_reason().as_deref(), Some("expired"));
    assert_eq!(
        socket.send("late").await,
        Err(WebSocketError::Closed { code: 4001 })
    );
    assert_eq!(server.await.unwrap(), Some(4001));
}

#[tokio::test]
async fn dropping_the_socket_and_its_senders_closes_it() {
    let (socket, mut server) = open(close_code).await;
    let sender = socket.sender();

    drop(socket);
    assert!(
        timeout(Duration::from_millis(100), &mut server)
            .await
            .is_err(),
        "a sender keeps the connection open"
    );

    drop(sender);
    assert_eq!(timeout(SOON, server).await.unwrap().unwrap(), Some(1000));
}

#[tokio::test]
async fn a_close_leaves_after_what_was_sent() {
    let (mut socket, server) = open(async |mut server| {
        let mut texts = 0;

        while let Some(Ok(frame)) = server.next().await {
            match frame {
                Frame::Text(_) => texts += 1,
                Frame::Close(frame) => {
                    let _ = server.flush().await;
                    return (texts, frame.unwrap());
                }
                _ => {}
            }
        }

        panic!("no close");
    })
    .await;

    for _ in 0..50 {
        socket.send("piece").await.unwrap();
    }
    socket.close_with(4002, "done").await.unwrap();

    let (texts, frame) = server.await.unwrap();

    assert_eq!(texts, 50);
    assert_eq!(
        (u16::from(frame.code), frame.reason),
        (4002, Utf8Bytes::from("done"))
    );
    assert_eq!(socket.close_code(), Some(4002));
    assert!(
        socket.close().await.is_ok(),
        "closing again is not an error"
    );
}

#[tokio::test]
async fn a_service_that_hangs_up_without_answering_the_close_is_1006() {
    let (mut socket, _server) =
        open(
            async |mut server| {
                while !matches!(server.next().await, Some(Ok(Frame::Close(_)))) {}
            },
        )
        .await;

    assert!(socket.close().await.is_ok());
    assert_eq!(socket.close_code(), Some(1006));
}

#[tokio::test]
async fn a_close_does_not_wait_for_who_receives() {
    let (mut socket, _server) = open(async |mut server| {
        for _ in 0..200 {
            server.send(Frame::text("noise")).await.unwrap();
        }
        close_code(server).await
    })
    .await;

    // The queue of 16 is full, and nobody receives.
    sleep(Duration::from_millis(100)).await;
    timeout(SOON, socket.close()).await.unwrap().unwrap();

    assert_eq!(socket.close_code(), Some(1000));
}

#[tokio::test]
async fn refuses_a_close_that_the_protocol_does_not_allow() {
    let (mut socket, _server) = open(echo).await;

    for code in [0, 999, 1005, 1006] {
        assert_eq!(
            socket.close_with(code, "").await,
            Err(WebSocketError::InvalidClose { code })
        );
    }
    assert!(socket.close_with(4000, &"x".repeat(124)).await.is_err());

    socket.send("open").await.unwrap();
    assert!(socket.receive().await.unwrap().is_some());
}
