# athenna-websocket

> Connect to WebSockets, send and receive messages.

Part of the [Athenna Framework](https://athenna.io). `WebSocket::connect()` opens a connection
to a service, as the live voice of an AI. Athenna answers the pings, notices a connection that
died and never lets a slow side fill the memory. The server and the channels come next.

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
athenna-websocket = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["websocket"] }
```

The feature `testing` has `WebSocket::fake()`, for your tests.
