# athenna-websocket

> Connect to WebSockets, and answer them in the routes of the application.

Part of the [Athenna Framework](https://athenna.io). `WebSocket::connect()` opens a connection
to a service, as the live voice of an AI. Athenna answers the pings, notices a connection that
died and never lets a slow side fill the memory. `WebSocket::route()` answers the browsers, in
the same port as the routes of `athenna-http`, and `WebSocket::channel()` groups them, so one
event reaches everyone who sees the same thing.

```rust
use athenna_common::prelude::*;
use athenna_websocket::prelude::*;

let mut socket = WebSocket::connect("wss://api.example.com/live")
    .header("Authorization", format!("Bearer {key}"))
    .await?;

socket.send(json!({ "type": "start" })).await?;

while let Some(message) = socket.receive().await? {
    println!("{}", message.text()?);
}
```

## Installation

Install only this crate:

```toml
[dependencies]
athenna-websocket = { version = "0.1", features = ["client", "server", "channels"] }
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["channels"] }
```

The features `client`, `server` and `channels` bring only that part, and `redis` connects the
channels of many servers. The library of the browser
is `@athenna/websocket-browser`, in `js/websocket-browser` of this repository.

The feature `testing` has `WebSocket::fake()` and the `.websocket()` of `TestRequest`, for your
tests.
