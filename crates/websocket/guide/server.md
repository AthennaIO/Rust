# WebSocket Server

> **TL;DR** `WebSocket::route()` answers the WebSockets of a path, in the same
> port as your routes. The method receives `ctx` and a `Socket`, and the connection closes
> when it returns. A `.middleware("auth")` refuses who may not connect, before it opens. In
> tests, `.websocket()` opens the connection in memory.

- [Introduction](#introduction)
- [Defining Routes](#defining-routes)
- [Who May Connect](#who-may-connect)
- [Other Sites](#other-sites)
- [Messages That You Start](#messages-that-you-start)
- [Closing and Errors](#closing-and-errors)
- [Configuration](#configuration)
- [Deploying](#deploying)
- [Testing](#testing)

## Introduction

An answer of HTTP ends the conversation. With a WebSocket, the page and the server keep
talking: the page sends what the user does, and the server sends what changed, without
asking every few seconds.

To use it, turn on the features `websocket` and `http` of `athenna-framework`. To connect to
the WebSocket of another service, see the [client](websocket.md).

## Defining Routes

Write the routes in a function with `#[routes]`, usually in `src/routes/websocket.rs`. The
method receives the context of the request and a `Socket`, the same one of the client:

```rust standalone_crate,no_run
# use athenna::prelude::*;
# use serde::Deserialize;
WebSocket::route("/orders/:id/live", OrderSocket::live)
    .middleware("auth")
    .name("orders.live");

#[derive(Deserialize)]
struct Typing {
    text: String,
}

#[controller]
pub struct OrderSocket;

impl OrderSocket {
    pub async fn live(&self, ctx: Context, mut socket: Socket) -> Result<()> {
        let id: u64 = ctx.request.param("id")?;

        socket.send(json!({ "type": "ready", "order": id })).await?;

        while let Some(message) = socket.receive().await? {
            let Typing { text } = message.json()?;

            socket.send(json!({ "type": "saved", "text": text })).await?;
        }

        Ok(())
    }
}
```

In the browser, no library is needed:

```js
const socket = new WebSocket(`wss://${location.host}/orders/7/live`)

socket.onmessage = event => console.log(JSON.parse(event.data))
socket.onopen = () => socket.send(JSON.stringify({ text: 'hello' }))
```

It is a route as the others. The groups and their prefixes, the middlewares, the session,
`.rate_limit()` and a `Context<MySchema>` work the same way, and all of them run before the
connection opens. `route:list` shows it as `WS`, and the OpenAPI document does not have it.

| Method | Description |
| --- | --- |
| `.middleware(name)` | Runs before the connection opens, and may refuse it. |
| `.name(name)` | The name for `Route::url()`. |
| `.rate_limit(limit)` | How many connections a client opens in a time. It does not count messages. |
| `.origins(["https://app.example.com"])` | The other sites that may connect. |
| `.protocols(["v2", "v1"])` | The protocols that you speak. `socket.protocol()` is the chosen one. |
| `.max_message_size(bytes)` | The biggest message to receive. |
| `.ping_interval(time)` | How often to check that the client is still there. |

## Who May Connect

A middleware says who may connect, as in any route. Its error is a normal answer, as a 401,
and the connection never opens:

```rust standalone_crate,no_run
# use athenna::prelude::*;
# async fn live(_: Context, _: Socket) -> Result<()> { Ok(()) }
WebSocket::route("/orders/:id/live", live)
    .middleware("session")
    .middleware(async |ctx: Context| {
        if !ctx.session.has("user_id")? {
            return Err(UnauthorizedException::new("Sign in first."));
        }

        Ok(())
    });
```

The browser sends the cookies of your site when it connects, so the session works. The
session is saved before the connection opens: the method reads it, and a change fails.

A browser cannot send the header `Authorization` in a WebSocket. When your page uses a token,
give it a signed URL that opens only once, in a route that checks the token. Put the user in the
URL too, so the method knows who connected. Nobody can change it without breaking the
signature:

```rust standalone_crate,no_run
# use athenna::prelude::*;
WebSocket::route("/orders/:id/live", async |ctx: Context, socket: Socket| {
    let user: Option<u64> = ctx.request.query("user")?;

    socket.send(json!({ "type": "ready", "user": user })).await?;

    Ok(())
})
.name("orders.live")
.middleware("signed_url");

Route::post("/orders/:id/live-url", async |ctx: Context| {
    let id: u64 = ctx.request.param("id")?;
    let user = ctx.data.get::<u64>("user_id")?; // what your middleware `auth` keeps
    let url = Route::single_use_signed_url(
        "orders.live",
        30.seconds(),
        json!({ "id": id, "user": *user }),
    )?;

    ctx.response.send(json!({ "url": url.replacen("http", "ws", 1) }))
})
.middleware("auth");
```

The URL opens one connection, and only in the next 30 seconds. To connect again, the page asks
for another one. It needs the feature `cache`, and [URL Generation](../../http/guide/urls.md#signed-urls)
says more about it.

## Other Sites

A browser lets any page open a WebSocket to your server, with the cookies of your user. So
Athenna only accepts the pages of your own host, and answers 403 to the others. Let another
site in with `.origins()`, or in the configuration for every route:

```rust standalone_crate,no_run
# use athenna::prelude::*;
# async fn live(_: Context, _: Socket) -> Result<()> { Ok(()) }
WebSocket::route("/live", live).origins(["https://app.example.com", "https://*.partner.com"]);
```

A program that is not a browser sends no `Origin`, and may always connect. Your middlewares
still check it.

## Messages That You Start

To send something without waiting for the client, use `tokio::select!`. Keep receiving too,
so you know when the client leaves:

```rust standalone_crate,no_run
# use athenna::prelude::*;
WebSocket::route("/clock", async |_: Context, mut socket: Socket| {
    let mut every = tokio::time::interval(1.seconds());

    loop {
        tokio::select! {
            _ = every.tick() => socket.send(json!({ "type": "tick" })).await?,
            message = socket.receive() => {
                if message?.is_none() {
                    return Ok(());
                }
            }
        }
    }
});
```

## Closing and Errors

The connection closes when the method returns. `socket.close_with(4001, "expired")` closes it
before, with a code and a reason of your own.

| What happened | The client sees |
| --- | --- |
| The method returned `Ok(())` | 1000 |
| The method failed or panicked | 1011, without the error |
| A message passed the limit | 1009 |
| The server is closing | 1001 |

An error of the method goes to your handler of errors, as in any route. A client that went
away makes `receive()` and `send()` fail once, and the `?` ends the method: that is not an
error of yours, so nothing is reported.

`message.json()?` ends the connection when a client sends something else. When you do not
write the client, answer the mistake in place of using `?`.

## Configuration

The section `websocket` has what every route uses, and a route may change its own:

```rust standalone_crate
# use athenna::prelude::*;
#[config]
fn websocket() -> WebSocketConfig {
    WebSocketConfig {
        origins: vec!["https://app.example.com".into()],
        max_connections: Some(10_000),
        ..WebSocketConfig::default()
    }
}
```

| Key | Default | Description |
| --- | --- | --- |
| `origins` | `[]` | The other sites that may connect. |
| `max_message_size` | 64 KB | The biggest message of a client. |
| `ping_interval` | 30 seconds | How often to check a quiet connection. Two checks without an answer close it. |
| `max_connections` | none | How many connections this server keeps. Past them, a new one answers 503. |

`http.timeout` counts only until the connection opens.

## Deploying

A proxy must pass the WebSocket on. In Nginx:

```nginx
location / {
    proxy_pass http://127.0.0.1:3000;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header Host $host;
}
```

When the server closes, as in a deploy, `receive()` gives `None` and the client sees the code
1001. Your methods have the time of `http.shutdown_timeout` to end. The page must connect
again by itself.

AWS Lambda has no WebSockets, and a request over HTTP/2 cannot become one: both answer 501.

## Testing

`.websocket()` opens the connection of a `TestRequest`, in memory and without a port. Turn on
the feature `test` in `[dev-dependencies]`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# WebSocket::route("/echo", async |_: Context, mut socket: Socket| {
#     while let Some(message) = socket.receive().await? {
#         socket.send(message.json::<Value>()?).await?;
#     }
#     Ok(())
# });
let mut socket = TestRequest::new().get("/echo").websocket().await;

socket.send(json!({ "text": "hello" })).await?;
socket.assert_receives(json!({ "text": "hello" })).await;
# Ok(())
# }
```

It takes everything that the request has, as `.with_session()` and `.header()`. A refused
connection is checked with its status:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# WebSocket::route("/private", async |_: Context, _: Socket| Ok(()))
#     .middleware(async |_: Context| Err(UnauthorizedException::new("Who are you?")));
TestRequest::new().get("/private").websocket().await.assert_refused(401);
# }
```

`assert_closed(1000)` reads until the connection closes, and checks its code.
