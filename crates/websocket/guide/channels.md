# WebSocket Channels

> **TL;DR** A channel is a group of connections with a name, as `orders.7`. Declare it with
> `WebSocket::channel()` and a `join` that says who may enter, after a `.middleware("auth")`.
> `WebSocket::to()` sends an event to everyone in it, and in the browser
> `socket.channel('orders.7')` receives it. With many servers, turn on the feature `redis` and set
> `WEBSOCKET_STORE`.

- [Introduction](#introduction)
- [Installation](#installation)
- [Defining Channels](#defining-channels)
- [Sending Events](#sending-events)
- [In the Browser](#in-the-browser)
- [Presence](#presence)
- [Receiving Messages](#receiving-messages)
- [Taking Someone Out](#taking-someone-out)
- [React](#react)
- [When the Connection Falls](#when-the-connection-falls)
- [Many Servers](#many-servers)
- [Configuration](#configuration)
- [Testing](#testing)

## Introduction

A page shows an order, and someone else pays it. With a channel, your code says "the order 7
was paid" and every page that shows it knows at once. The page does not ask every few seconds,
and you do not keep a list of who is connected.

A page opens one connection and enters as many channels as it needs. When you want a
conversation with only one page instead, as the audio of a call, see the
[WebSocket server](server.md).

The channels live in the memory of one server. With more than one, [connect them](#many-servers)
through Redis.

## Installation

Turn on the feature `channels` of `athenna-framework`, which brings `websocket` and `http`. The
application needs an `APP_KEY`, which signs who may enter a channel. In the page, install the
library of the browser:

```shell
npm install @athenna/websocket-browser
```

## Defining Channels

Declare the channels in a function with `#[routes]`, usually in `src/routes/channels.rs`. The
parts of a name have a dot between them, and a part with `:` is a parameter:

```rust standalone_crate,no_run
use athenna::prelude::*;

#[routes]
pub fn channels() {
    WebSocket::channel("orders.:id", OrderChannel::join).middleware("auth");
    WebSocket::public("news");
}

#[controller]
pub struct OrderChannel;

impl OrderChannel {
    pub async fn join(&self, ctx: Context) -> Result<bool> {
        let order: u64 = ctx.request.param("id")?;
        let user = ctx.data.get::<u64>("user_id")?;

        Ok(is_owner(*user, order).await?)
    }
}
# async fn is_owner(_: u64, _: u64) -> Result<bool> { Ok(true) }
```

The middleware says **who** the person is, and the `join` says if this person **may enter**. A
channel that nobody declared refuses everyone.

A `WebSocket::public()` channel lets everyone in without asking, so no middleware protects it, not
even the ones of a group. Send nothing private in it. Only the server sends there.

To enter, the browser sends a normal request of HTTP. So the session, a token, `.rate_limit()`
and the groups of routes work as always, and `route:list` shows the channels. The prefix of a
group does not change the name of a channel.

## Sending Events

Send an event from anywhere in the application, with its name and its data:

```rust standalone_crate,no_run
# use athenna::prelude::*;
pub async fn pay(ctx: Context) -> Result<Response> {
    let order: u64 = ctx.request.param("id")?;

    WebSocket::to(format!("orders.{order}"))
        .except(&ctx)
        .send("paid", json!({ "total": 42 }))
        .await?;

    ctx.response.send(())
}
```

`.except(&ctx)` leaves out the page that made the request, which already knows what changed. It
works when the page sends the id of its connection:

```js
await fetch('/orders/7/pay', { method: 'POST', headers: { 'X-Socket-ID': socket.id } })
```

An event is for who is in the channel now. Nobody keeps it for later, so save in the database
what must not be lost.

## In the Browser

Create one client for the page. It connects when you open the first channel:

```js
import { WebSocketClient } from '@athenna/websocket-browser'

export const socket = new WebSocketClient()

const order = socket.channel('orders.7')

const stop = order.on('paid', data => console.log(data.total))

order.onError(error => console.log(error.status)) // 403 when `join` refused
stop() // no longer receives this event
order.leave() // out of the channel
```

Use `socket.public('news')` for a public channel. The cookies go by themselves. With a token, or
with the API in another address, give them to the client:

```js
const socket = new WebSocketClient({
  url: 'https://api.example.com/websocket',
  headers: () => ({ Authorization: `Bearer ${token()}` })
})
```

Another address also needs its pages in `websocket.origins` and in [CORS](../../http/guide/security-headers.md#cors).

## Presence

A presence channel shows who is in it. Its `join` returns a `Member`, with an id and what the
others see, or `None` to refuse:

```rust standalone_crate,no_run
# use athenna::prelude::*;
WebSocket::presence("rooms.:id", RoomChannel::join).middleware("auth");

#[controller]
pub struct RoomChannel;

impl RoomChannel {
    pub async fn join(&self, ctx: Context) -> Result<Option<Member>> {
        let user = ctx.data.get::<u64>("user_id")?;

        Ok(Some(Member::new(*user, json!({ "name": "Ana" }))))
    }
}
```

In the browser, a person with two tabs counts once:

```js
const room = socket.presence('rooms.3')

room.onHere(members => console.log(members.map(member => member.info.name)))
room.onJoin(member => console.log(`${member.info.name} came`))
room.onLeave(member => console.log(`${member.info.name} left`))
```

In the server, `WebSocket::to("rooms.3").members().await?` gives the same list.

## Receiving Messages

The page may send to the server in two ways. Use a route of HTTP to save something, as a message
of a chat: it has its validation, its status and its middlewares each time. Use the channel for
many small messages, as the cursor of a board. Receive them with `.on()`:

```rust standalone_crate,no_run
# use athenna::prelude::*;
# use serde::Serialize;
WebSocket::channel("boards.:id", BoardChannel::join)
    .middleware("auth")
    .on("move", BoardChannel::moved);

#[derive(Debug, Serialize, Validate)]
pub struct Cursor {
    #[validate(max(5000))]
    pub x: u32,
    #[validate(max(5000))]
    pub y: u32,
}

#[controller]
pub struct BoardChannel;

impl BoardChannel {
#     pub async fn join(&self, _: Context) -> Result<bool> { Ok(true) }
    pub async fn moved(&self, ctx: ChannelContext, cursor: Cursor) -> Result<()> {
        ctx.others().send("moved", cursor).await
    }
}
```

```js
const board = socket.channel('boards.7')

board.send('move', { x: 10, y: 20 }) // false while the page is not in the channel
await board.request('move', { x: 10, y: 20 }) // waits for what the method returned
```

`request` fails with the error of the method, as the 422 of a field that is not valid. The
errors go to your [handler of errors](../../http/guide/errors.md) too.

There is no request in a `ChannelContext`, so it has no headers and no session. It has
`ctx.param("id")`, `ctx.member()` with who the `join` returned, `ctx.json()`, `ctx.everyone()`
and `ctx.others()`.

> [!WARNING]
> The middlewares and the `join` run when the person enters, and not for each message. When you
> take the access of someone away, [take the person out](#taking-someone-out) too.

### Whispers

For what the server does not need to know, as "typing…", let the pages talk to each other with
`.whispers()`:

```rust standalone_crate,no_run
# use athenna::prelude::*;
# async fn join(_: Context) -> Result<bool> { Ok(true) }
WebSocket::channel("chats.:id", join).middleware("auth").whispers();
```

```js
chat.whisper('typing', { name: 'Ana' })
chat.onWhisper('typing', ({ name }) => console.log(`${name} is typing…`))
```

The server does not check a whisper, so anyone in the channel may write anything in one.

## Taking Someone Out

A logout closes the connections of its browser by itself, when the session ends with
`invalidate()` or `flush()`. The channels need the middleware `session` for it:

```rust
# use athenna::prelude::*;
pub async fn logout(ctx: Context) -> Result<Response> {
    ctx.session.invalidate()?;

    ctx.response.redirect_to("/")
}
```

`ctx.session.forget("user_id")` closes nothing, as the session goes on.

To close every connection of a person, as when you block an account, say first who the person of
a connection is, beside the channels. It runs after the middlewares, and `None` is a guest:

```rust standalone_crate,no_run
# use athenna::prelude::*;
WebSocket::identify(async |ctx: Context| Ok(ctx.data.get::<u64>("user_id").ok()));
```

Then take the access away, and call `disconnect()`:

```rust
# use athenna::prelude::*;
# async fn save_as_blocked(_: u64) -> Result<()> { Ok(()) }
pub async fn block(user_id: u64) -> Result<()> {
    save_as_blocked(user_id).await?;

    WebSocket::disconnect(user_id).await
}
```

The browsers connect again and ask to enter each channel. So who lost the access is refused, and
who still has it only reads the data again. Use it with tokens too, as they have no session. A
session that only expires closes nothing, and a public channel does not know who is in it.

## React

The hooks open the channel with the component and leave it when nobody else uses it:

```jsx
import { useChannel, usePresence, useReconnect } from '@athenna/websocket-browser/react'

function Order({ id, reload }) {
  const { isJoined, error } = useChannel(`orders.${id}`, 'paid', () => reload())
  const { members } = usePresence(`rooms.${id}`)

  useReconnect(reload)

  return <p>{error ? 'You may not see this order.' : `${members.length} here`}</p>
}
```

`usePublicChannel` is for a public channel, and `useConnectionStatus` tells if the page is
connected. A `null` name opens nothing. To use a client with options, put
`<WebSocketProvider value={socket}>` around the application.

## When the Connection Falls

The library connects again, with a longer wait after each try, and enters the same channels. The
`join` runs again, so who lost the access stays out.

What was sent meanwhile is lost. Read the data of the page again when it comes back:

```js
socket.onReconnect(() => reload())
```

A page that does not read its messages in time is disconnected, and comes back the same way. So
a slow phone never holds your code nor the others.

## Many Servers

Each connection belongs to one server, so the others need a way to reach it. Turn on the feature
`redis`, and give the channels a [store of the cache](../../cache/guide/cache.md) that lives in
Redis:

```shell
WEBSOCKET_STORE=redis
REDIS_URL=redis://127.0.0.1:6379
```

Your code stays the same. The events, the whispers, the presence, a logout and `disconnect()` now
reach every server with the same `APP_KEY` and the same store. A command, a scheduled task or a
worker of a queue is another process, so it needs this to send to the browsers, even with a
single server.

When Redis does not answer, each server goes on alone, and the error goes to the log:

- `send()` reaches who is in the same server and never fails for it. The others receive the event
  when Redis comes back, if that takes less than a minute.
- A server that lost an event of the others closes its connections, a few at a time. The browsers
  come back by themselves and `onReconnect` runs, so read the data of the page again there. When
  nothing was lost, as when the connection with Redis falls for a moment, nobody is disconnected.
  A Redis that comes back without its data counts as a loss.
- A presence channel shows the people of the same server.
- `disconnect()` returns an error, as someone may still be connected to another server. The order
  waits there, and goes when Redis comes back.

A server that dies leaves the presence channels after about 30 seconds.

What someone **must** receive, as a receipt, goes by email or a notification, through a queue: even
with everything up, the page may be closed.

> [!NOTE]
> Who can read the Redis sees the events and who is in each channel. Two applications that share a
> Redis never hear each other, as the names there come from the `APP_KEY`.

## Configuration

The channels use the section `websocket`, as [the server](server.md#configuration) does, and
four options of their own:

| Option | Default | What it does |
| --- | --- | --- |
| `path` | `/websocket` | Where the channels answer. Change the `url` of the client too. |
| `max_channels` | `100` | How many channels a connection may be in. |
| `max_messages_per_second` | `100` | How many messages a page may send. The others are dropped. |
| `store` | `WEBSOCKET_STORE` | The store that connects many servers. Without it, or with a store in memory, there is one. |

The channels speak the protocol of Pusher, so its clients for other languages may connect too,
with a function of yours that asks to enter.

## Testing

`.join()` of a `TestRequest` opens a connection and enters, in memory:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
# WebSocket::channel("orders.:id", async |ctx: Context| {
#     Ok(ctx.request.header("authorization") == Some("Bearer token"))
# })
# .on("move", async |ctx: ChannelContext| ctx.json::<Value>());
let mut order = TestRequest::new().authorize("Bearer token").join("orders.7").await;

order.assert_joined();
WebSocket::to("orders.7").send("paid", json!({ "total": 42 })).await?;
order.assert_receives("paid", json!({ "total": 42 })).await;

let answer = order.request("move", json!({ "x": 10 })).await;

assert_eq!(answer["data"]["x"], 10);
TestRequest::new().join("orders.7").await.assert_refused(403);
# Ok(())
# }
```

After a logout or a `disconnect()`, `order.assert_disconnected().await` checks that the server
closed the connection.

With `websocket.store`, turn it into memory, so no test needs a Redis:
`Config::set("cache.stores.redis", StoreConfig::memory())?`.

To know only if something was sent, nobody needs to be in the channel:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# WebSocket::public("news");
WebSocket::to("news").send("rain", json!({ "city": "Lima" })).await?;

WebSocket::assert_sent("news", "rain", json!({ "city": "Lima" }));
WebSocket::assert_not_sent("news", "snow");
# Ok(())
# }
```
