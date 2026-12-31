//! The server on AWS Lambda, against a fake Runtime API of Lambda. The function runs in a
//! child process, which receives the variables that Lambda gives.
#![cfg(feature = "aws-lambda")]
#![allow(clippy::unwrap_used, clippy::panic)]

use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use athenna_http::prelude::*;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const CHILD: &str = "ATHENNA_LAMBDA_CHILD";

/// The function: the routes, and the loop of Lambda until the Runtime API goes away.
fn function() {
    Route::get("/orders/:id", async |ctx: Context| {
        let id: u64 = ctx.request.param("id")?;

        ctx.response.send(json!({
            "id": id,
            "ip": ctx.request.ip(),
            "protocol": ctx.request.protocol(),
            "page": ctx.request.query::<String>("page")?,
        }))
    });
    Route::post("/orders", async |ctx: Context| {
        let body = ctx.request.body().clone();

        ctx.response
            .status(201)
            .send(json!({ "received": body, "ip": ctx.request.ip() }))
    });

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let error = runtime.block_on(Server::aws_lambda()).unwrap_err();

    assert_eq!(error.code, "E_AWS_LAMBDA");
}

#[test]
fn the_events_of_api_gateway_and_of_a_load_balancer_are_answered_by_the_routes() {
    if std::env::var_os(CHILD).is_some() {
        return function();
    }

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let events = vec![api_gateway_event(), load_balancer_event()];
    let (address, answers) = runtime.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        (address, tokio::spawn(runtime_api(listener, events)))
    });
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "the_events_of_api_gateway_and_of_a_load_balancer_are_answered_by_the_routes",
            "--exact",
            "--nocapture",
        ])
        .env(CHILD, "1")
        // Outside of production, any host is trusted.
        .env("APP_ENV", "test")
        .env("AWS_LAMBDA_RUNTIME_API", address.to_string())
        .env("AWS_LAMBDA_FUNCTION_NAME", "orders")
        .env("AWS_LAMBDA_FUNCTION_MEMORY_SIZE", "128")
        .env("AWS_LAMBDA_FUNCTION_VERSION", "1")
        .status()
        .unwrap();

    assert!(status.success(), "the function failed: {status}");

    let answers = runtime.block_on(answers).unwrap();
    let gateway = &answers[0];
    let body: Value = serde_json::from_str(gateway["body"].as_str().unwrap()).unwrap();

    assert_eq!(gateway["statusCode"], 200);
    assert_eq!(
        body,
        json!({ "id": 7, "ip": "203.0.113.7", "protocol": "https", "page": "2" })
    );

    let balancer = &answers[1];
    let body: Value = serde_json::from_str(balancer["body"].as_str().unwrap()).unwrap();

    assert_eq!(balancer["statusCode"], 201);
    // The last address of `X-Forwarded-For` is the one that the load balancer saw.
    assert_eq!(
        body,
        json!({ "received": { "item": "book" }, "ip": "203.0.113.9" })
    );
}

#[tokio::test]
async fn outside_of_lambda_it_says_so() {
    let error = Server::aws_lambda().await.unwrap_err();

    assert_eq!(error.code, "E_AWS_LAMBDA");
    assert!(
        error
            .message
            .contains("`AWS_LAMBDA_RUNTIME_API` is not set"),
        "{}",
        error.message
    );
}

/// The Runtime API of Lambda: it gives each event, keeps each answer, and then goes away,
/// which ends the loop of the function.
async fn runtime_api(listener: TcpListener, events: Vec<Value>) -> Vec<Value> {
    let mut answers = Vec::new();
    let mut events = events.into_iter().enumerate();

    loop {
        let (mut stream, _) = listener.accept().await.unwrap();
        let (head, body) = read(&mut stream).await;
        let line = head.lines().next().unwrap_or_default().to_string();

        if line.starts_with("GET /2018-06-01/runtime/invocation/next") {
            let Some((index, event)) = events.next() else {
                // No more events: the function stops on its next call.
                return answers;
            };
            let deadline = SystemTime::now()
                .checked_add(Duration::from_secs(60))
                .unwrap()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis();
            let body = event.to_string();
            let answer = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                 lambda-runtime-aws-request-id: {index}\r\n\
                 lambda-runtime-deadline-ms: {deadline}\r\n\
                 lambda-runtime-invoked-function-arn: arn:aws:lambda:us-east-1:123456789012:function:orders\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );

            stream.write_all(answer.as_bytes()).await.unwrap();
        } else if line.starts_with("POST /2018-06-01/runtime/invocation/") {
            answers.push(serde_json::from_slice(&body).unwrap());
            stream
                .write_all(
                    b"HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await
                .unwrap();
        } else {
            panic!(
                "the function called {line}: {}",
                String::from_utf8_lossy(&body)
            );
        }
    }
}

/// Read a request: its head, and its body by `content-length`.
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

    (head, bytes[end..end + length].to_vec())
}

/// A request of an HTTP API of API Gateway.
fn api_gateway_event() -> Value {
    json!({
        "version": "2.0",
        "routeKey": "$default",
        "rawPath": "/orders/7",
        "rawQueryString": "page=2",
        "headers": {
            "host": "api.example.com",
            "x-forwarded-for": "198.51.100.1",
            "x-forwarded-proto": "https"
        },
        "requestContext": {
            "accountId": "123456789012",
            "apiId": "orders",
            "domainName": "api.example.com",
            "domainPrefix": "api",
            "http": {
                "method": "GET",
                "path": "/orders/7",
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

/// A request of an Application Load Balancer.
fn load_balancer_event() -> Value {
    json!({
        "requestContext": {
            "elb": {
                "targetGroupArn": "arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/orders/1"
            }
        },
        "httpMethod": "POST",
        "path": "/orders",
        "queryStringParameters": {},
        "headers": {
            "host": "orders.example.com",
            "content-type": "application/json",
            "x-forwarded-for": "198.51.100.1, 203.0.113.9",
            "x-forwarded-proto": "https",
            "x-forwarded-port": "443"
        },
        "body": "{\"item\":\"book\"}",
        "isBase64Encoded": false
    })
}
