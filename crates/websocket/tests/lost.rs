//! The connections that end without a goodbye.

#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use std::time::Duration;

use athenna_websocket::prelude::*;
use futures_util::{SinkExt, StreamExt};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::accept_async;

use support::{SOON, connect, open, tcp};

#[tokio::test]
async fn a_connection_that_falls_is_an_error_once() {
    let (mut socket, _server) = open(async |server| drop(server)).await;

    let error = socket.receive().await.unwrap_err();

    assert!(matches!(error, WebSocketError::Lost { .. }));
    assert!(socket.receive().await.unwrap().is_none());
    assert_eq!(socket.close_code(), Some(1006));
}

#[tokio::test]
async fn a_service_that_stops_answering_the_pings_is_lost() {
    let (address, _server) = tcp(async |stream| {
        // It accepts the WebSocket and never reads again.
        let server = accept_async(stream).await.unwrap();

        sleep(SOON * 2).await;
        drop(server);
    })
    .await;
    let mut socket = connect(address)
        .ping_interval(Duration::from_millis(50))
        .await
        .unwrap();
    let error = timeout(SOON, socket.receive()).await.unwrap().unwrap_err();

    assert!(matches!(error, WebSocketError::Lost { .. }));
}

#[tokio::test]
async fn a_quiet_service_that_answers_the_pings_stays_open() {
    let (address, _server) = tcp(async |stream| {
        let mut server = accept_async(stream).await.unwrap();

        // Reading is what answers the pings.
        let _ = timeout(Duration::from_millis(500), server.next()).await;
        while let Ok(Some(Ok(frame))) = timeout(Duration::from_millis(100), server.next()).await {
            if frame.is_text() {
                server.send(frame).await.unwrap();
            }
        }
    })
    .await;
    let mut socket = connect(address)
        .ping_interval(Duration::from_millis(50))
        .await
        .unwrap();

    sleep(Duration::from_millis(400)).await;
    socket.send("still here").await.unwrap();

    let message = timeout(SOON, socket.receive()).await.unwrap().unwrap();

    assert_eq!(message.unwrap().text().unwrap(), "still here");
}
