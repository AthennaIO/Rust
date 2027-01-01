# WebSocket Client

> **TL;DR** `WebSocket::connect()` opens a connection to a service and gives you a `Socket`.
> Send with `send()`, or `send_bytes()` for audio, and read with `receive()` in a loop until
> it gives `None`. In tests, `WebSocket::fake()` answers in place of the service.

- [Introduction](#introduction)
- [Connecting](#connecting)
- [Messages](#messages)
- [Sending While Receiving](#sending-while-receiving)
- [Closing](#closing)
- [Lost Connections](#lost-connections)
- [Testing](#testing)

## Introduction

A WebSocket is a connection that stays open, where both sides send messages whenever they
want. Many services offer one for what happens live, as the voice of an AI: you send pieces
of audio and receive the text while the person is still talking.

`WebSocket::connect()` opens the connection and gives you a `Socket`:

```rust standalone_crate,no_run
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
let mut socket = WebSocket::connect("wss://api.example.com/live").await?;

socket.send(json!({ "type": "start" })).await?;

while let Some(message) = socket.receive().await? {
    println!("{}", message.text()?);
}
# Ok(())
# }
```

To use it, turn on the feature `websocket` of `athenna-framework`. To answer the WebSockets of
your own pages, see the [server](server.md).

## Connecting

The options go after `connect()`, and `.await` opens the connection:

```rust standalone_crate,no_run
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# let key = "key";
let socket = WebSocket::connect("wss://api.example.com/live")
    .header("Authorization", format!("Bearer {key}"))
    .query("model", "voice-1")
    .connect_timeout(5.seconds())
    .await?;
# Ok(())
# }
```

| Method | Description |
| --- | --- |
| `.header(name, value)` | A header of the request, as `Authorization`. |
| `.query(name, value)` | A parameter of the URL, encoded for you. |
| `.protocols(["v2", "v1"])` | The protocols you speak. `socket.protocol()` is the one the service chose. |
| `.connect_timeout(time)` | The most it takes to open, 10 seconds by default. |
| `.max_message_size(bytes)` | The biggest message to receive, 16 MB by default. |
| `.ping_interval(time)` | How often to check that the connection is alive, 30 seconds by default. |

When the service refuses the connection, the error is a `WebSocketError::Refused` with its
`status` and its `body`, which you read with `body.text()` or `body.json()`. The errors never show the query of the URL, which may have a token.

The proxy of the variables `HTTP_PROXY` and `HTTPS_PROXY` is not used.

## Messages

`send()` writes a value as JSON, and a text as it is. `send_bytes()` sends bytes, as audio.

`receive()` waits for the next message. Read it with `json()`, `text()` or `bytes()`. An enum
is a good type for a service that sends many kinds of message:

```rust standalone_crate,no_run
# use athenna::prelude::*;
# use serde::Deserialize;
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Transcript {
    Partial { text: String },
    Final { text: String },
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# let mut socket = WebSocket::connect("wss://api.example.com/live").await?;
while let Some(message) = socket.receive().await? {
    match message.json()? {
        Transcript::Partial { text } => println!("... {text}"),
        Transcript::Final { text } => println!("{text}"),
    }
}
# Ok(())
# }
```

Always receive, also when you only want to send. After 16 messages that nobody received,
Athenna stops reading, so your memory does not grow, and the service may close the connection.

## Sending While Receiving

`socket.sender()` gives a copy that only sends, for another task:

```rust standalone_crate,no_run
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# let pieces: Vec<Vec<u8>> = vec![];
let mut socket = WebSocket::connect("wss://api.example.com/live").await?;
let sender = socket.sender();

tokio::spawn(async move {
    for piece in pieces {
        sender.send_bytes(piece).await?;
    }

    Ok::<(), WebSocketError>(())
});

while let Some(message) = socket.receive().await? {
    println!("{}", message.text()?);
}
# Ok(())
# }
```

When 16 messages still wait for a slow connection, `send()` waits until one of them leaves.

## Closing

`socket.close()` sends what is waiting, says goodbye and waits for the answer. Use
`close_with(4001, "expired")` to send a code and a reason of your own. Dropping the socket and
its senders closes the connection too, without waiting.

When the service closes the connection, `receive()` gives `None`, and `close_code()` and
`close_reason()` say why.

## Lost Connections

A connection may end without a goodbye, as when the network fails. Then `receive()` fails
once with `WebSocketError::Lost`, and `close_code()` is 1006.

Athenna does not connect again by itself. The token of a URL often works only once, and only
your code knows what has to be sent again. Call `connect()` again when you need to.

## Testing

`WebSocket::fake()` answers in place of the service, in memory. Turn on the feature `test` in
`[dev-dependencies]`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
let fake = WebSocket::fake().with("api.example.com/*", [
    json!({ "type": "final", "text": "Good morning" }),
]);

let mut socket = WebSocket::connect("wss://api.example.com/live").await?;
socket.send("start").await?;

let message: Value = socket.receive().await?.unwrap().json()?;

assert_eq!(message["text"], "Good morning");
fake.assert_sent_count(1);
# Ok(())
# }
```

The answer may also be a status that refuses, as `401`, or a function that talks as the
service:

```rust standalone_crate
# use athenna::prelude::*;
WebSocket::fake()
    .with("api.example.com/private", 401)
    .with("api.example.com/echo", |mut socket: Socket| async move {
        while let Some(message) = socket.receive().await? {
            socket.send(message.text()?).await?;
        }

        Ok(())
    });
```

`fake.sent()` has the messages that your code sent, and `fake.connections()` the URL and the
headers of each connection. A URL without a pattern goes to the network as always.
`Mock::restore_all()` turns the fake off.
