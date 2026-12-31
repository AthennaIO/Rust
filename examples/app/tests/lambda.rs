//! `src/bin/lambda.rs`: the application on AWS Lambda, against a fake Runtime API of Lambda.
#![cfg(feature = "aws-lambda")]
#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use support::text;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn lambda() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lambda"));

    command
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("APP_ENV")
        .env_remove("AWS_LAMBDA_RUNTIME_API");
    command
}

#[test]
fn outside_of_lambda_the_program_says_so() {
    let output = lambda().output().unwrap();
    let text = text(&output);

    assert_eq!(output.status.code(), Some(1), "{text}");
    assert!(
        text.contains("`AWS_LAMBDA_RUNTIME_API` is not set"),
        "{text}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_event_of_api_gateway_is_answered_by_the_routes() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let api = tokio::spawn(runtime_api(listener));
    let output = lambda()
        .env("AWS_LAMBDA_RUNTIME_API", address.to_string())
        .env("AWS_LAMBDA_FUNCTION_NAME", "app")
        .env("AWS_LAMBDA_FUNCTION_MEMORY_SIZE", "128")
        .env("AWS_LAMBDA_FUNCTION_VERSION", "1")
        .output()
        .unwrap();
    let text = text(&output);
    let answer = api.await.unwrap();

    assert_eq!(answer["statusCode"], 200, "{text}");
    assert_eq!(answer["body"], "ok");
    assert!(text.contains("AppProvider successfully booted"), "{text}");
    // The Runtime API went away after the event, which ends the function.
    assert_eq!(output.status.code(), Some(1), "{text}");
}

/// The Runtime API of Lambda: one event, its answer, and then it goes away.
async fn runtime_api(listener: TcpListener) -> Value {
    let mut sent = false;

    loop {
        let (mut stream, _) = listener.accept().await.unwrap();
        let (line, body) = read(&mut stream).await;

        if line.starts_with("GET /2018-06-01/runtime/invocation/next") && !sent {
            sent = true;

            let deadline = SystemTime::now()
                .checked_add(Duration::from_secs(60))
                .unwrap()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis();
            let event = event().to_string();
            let answer = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                 lambda-runtime-aws-request-id: 1\r\n\
                 lambda-runtime-deadline-ms: {deadline}\r\n\
                 lambda-runtime-invoked-function-arn: arn:aws:lambda:us-east-1:123456789012:function:app\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n{event}",
                event.len()
            );

            stream.write_all(answer.as_bytes()).await.unwrap();
        } else if line.starts_with("POST /2018-06-01/runtime/invocation/1/response") {
            stream
                .write_all(
                    b"HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await
                .unwrap();

            return serde_json::from_slice(&body).unwrap();
        } else {
            panic!(
                "the function called {line}: {}",
                String::from_utf8_lossy(&body)
            );
        }
    }
}

/// The first line of a request and its body, by `content-length`.
async fn read(stream: &mut TcpStream) -> (String, Vec<u8>) {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 4096];

    let end = loop {
        let read = stream.read(&mut buffer).await.unwrap();

        bytes.extend_from_slice(&buffer[..read]);

        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break end + 4;
        }

        assert!(read > 0, "the request ended before its head");
    };
    let head = String::from_utf8_lossy(&bytes[..end]).to_string();
    let length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;

            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);

    while bytes.len() < end + length {
        let read = stream.read(&mut buffer).await.unwrap();

        assert!(read > 0, "the request ended before its body");
        bytes.extend_from_slice(&buffer[..read]);
    }

    let line = head.lines().next().unwrap_or_default().to_string();

    (line, bytes[end..end + length].to_vec())
}

/// A request of an HTTP API of API Gateway.
fn event() -> Value {
    json!({
        "version": "2.0",
        "routeKey": "$default",
        "rawPath": "/health",
        "rawQueryString": "",
        "headers": { "host": "localhost" },
        "requestContext": {
            "accountId": "123456789012",
            "apiId": "app",
            "domainName": "localhost",
            "domainPrefix": "localhost",
            "http": {
                "method": "GET",
                "path": "/health",
                "protocol": "HTTP/1.1",
                "sourceIp": "203.0.113.7",
                "userAgent": "curl"
            },
            "requestId": "one",
            "routeKey": "$default",
            "stage": "$default",
            "time": "30/Dec/2026:12:00:00 +0000",
            "timeEpoch": 1_798_632_000_000_u64
        },
        "isBase64Encoded": false
    })
}
