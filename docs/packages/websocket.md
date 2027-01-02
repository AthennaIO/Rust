# websocket

> Connect to WebSockets, serve them and send messages to channels.

- Crate: `athenna-websocket`
- Crates underneath: tokio-tungstenite for the protocol, rustls and rustls-platform-verifier for the TLS of the client
- Depends on: [common](common.md), and the server on [config](config.md), [http](http.md) and [ioc](ioc.md). Many servers use [cache](cache.md)
- Guide: [WebSocket Client](../../crates/websocket/guide/websocket.md) , [WebSocket Server](../../crates/websocket/guide/server.md) and [WebSocket Channels](../../crates/websocket/guide/channels.md)
- Library of the browser: `@athenna/websocket-browser`, in `js/websocket-browser`

The Node.js version has no WebSocket, so nothing is ported.

## Decisions

Approved on 2027-01-01.

- It is a package of its own, and not part of `http`, as in other frameworks. It consumes, serves and has channels, and the three use the same `Socket`.
- The parts, in order: the client, the server, the channels, and the channels of many servers through Redis. All of them are written.
- The server runs in the port and in the process of `http`, with routes of its own. The middlewares refuse before the connection opens. Only the site itself may connect from a browser, unless the configuration allows other origins.
- A browser opens a connection with its session, or with a signed URL that opens once when it has a token, and each channel has an authorization of its own.
- The channels speak the protocol of Pusher, and the browser uses a JavaScript library of Athenna.

### Client

- `WebSocket::connect(url)` has its options after the call and opens with `.await`. It fails for a URL that is not `ws` or `wss`, and for one with a user or a password.
- The certificates are the ones that the system trusts, as in `HttpClient`.
- A connection that is lost does not open again by itself: the token of a URL may work only once, and only the project knows what to send again.
- `close()` uses the code 1000 and `close_with(code, reason)` one of the project. `close_code()` gives the codes of the browser: 1005 without a code and 1006 for a lost connection, also when the other side hangs up without answering a close.
- `receive()` gives `None` after a close, whatever its code, and fails once when the connection is lost.
- `text()` and `json()` also read a binary message, as some services send JSON in one.
- The limits are options of each connection. The section `websocket` is only of the server.
- A socket dropped without `close()` closes by itself in its task, and the shutdown of the application does not wait for it.
- `WebSocket::fake()` answers in memory, through the same protocol.

### Server

- `WebSocket::route(path, method)` is a `GET` of `http` under it, so the groups, the middlewares, the session, the rate limits and the `RouteSchema` are the ones of `http`. `route:list` shows `WS`, and the OpenAPI document leaves it out.
- There is no `.authorize()`: who may connect is the work of a middleware, as in any route.
- The method begins only after the 101 left. When a middleware fails after `ctx.next()`, the client receives the error and the method never runs.
- The connection closes when the method returns, also while a `sender()` still exists: 1000, or 1011 after an error or a panic, which goes to the handler of errors. A client that went away is not reported.
- The session is saved before the connection opens. The method reads it, and a change is the error `E_SESSION_SAVED`. A WebSocket never becomes the page that `back()` goes to.
- The checks of the request and of the origin run before the middlewares of the route, and after the global ones and the ones of its groups.
- Codes: 426 for a plain request, 400 for a broken one, 403 for another site, 503 past `max_connections`, and 501 for HTTP/2 and AWS Lambda.
- `http` has one hidden entrance for it, `__private::upgrade`. `Server::close()` waits for the sockets in the same `http.shutdown_timeout`.
- The log of the request is written at the 101, and another one at the end, with the method `WS`, the code of the close and the duration.
- `.websocket()` of a `TestRequest` goes through the same code, over a connection in memory.

### Channels

Approved on 2027-01-01.

- The feature `channels` is off by default, and the one of the facade brings `websocket` and `http`.
- `WebSocket::channel()` is private, `presence()` shows who is in it, and `public()` is the only one that lets everyone in. The browser enters a public one without asking, so `public()` returns nothing to chain: a middleware there would protect nothing. A name that nobody declared is refused, also as a public one.
- The middleware says who the person is and the `join` if the person may enter. Each channel is a `POST` of `http` under it, `<path>/channels/orders/:id`, so the middlewares, the groups, the rate limits and `route:list` are the ones of the routes, and the router finds two channels with the same name. The prefix of a group is left out, as the browser does not know it. `orders.new` wins over `orders.:id`, as in the routes.
- The browser asks by HTTP because it cannot send the header `Authorization` when it opens a WebSocket. The answer has a signature, HMAC-SHA256 with a key derived from `APP_KEY`, of the connection, the channel and the member, which lasts one minute.
- The browser sends to the server by a route or by the channel, with `.on()`, as Lenon decided. A struct with `#[derive(Validate)]` is checked before the method, with the feature `validator`. `request()` waits for an answer, which is the event `athenna:reply`, of ours, as Pusher has none.
- An error of a method goes to the handler of errors and the connection stays open. A message that is not a JSON of the protocol closes it with 1011, as in a route.
- A message to a channel never waits for a browser. With 256 messages waiting, the connection closes with 4200 and the browser connects again. This goes to the handler of errors too.
- Past `max_messages_per_second`, the messages are dropped, with one error in each second.
- `WebSocket::to()` fails for a channel that nobody declared, as it is a mistake of the code. `send()` and `members()` are async, so the channels of many servers need no change in a project.
- The library is not Laravel Echo nor pusher-js, but pusher-js is in its tests, to prove the protocol.

### Taking a person out

Approved on 2027-01-01, as the first half of part 4.

- The end of a session, with `flush()` or `invalidate()`, closes the connections of its browser, and `WebSocket::disconnect(user)` all the ones of a person. `http` tells it through a hidden listener, as it does not know this package, and only after the session is saved: a browser that came back before would still find the old one.
- `regenerate()` closes nothing: the connections follow the new id.
- `WebSocket::identify()` says who the person is, as a `join` that returns a `bool` does not. Without it, `disconnect()` is an error, as it would find nobody.
- The connection closes, instead of only leaving the channels, as the signature to enter is valid for one minute in the same connection. One that opened before the disconnect and did not use its signature yet is closed when it tries.
- The code is 4200. With one of 4000 to 4099, the browser would not come back, and another device that is still logged in would lose its channels.
- The signature carries who the person and the session are as codes, an HMAC with a key derived from `APP_KEY`, since a script of the page may read it.

### Many servers

Approved on 2027-01-01, as the second half of part 4. Reverb, of PHP, is the model.

- The feature `redis` and `websocket.store`, both off by default. The `redis` of the facade turns the one of this package on, and it does not turn `channels` on, so who only wants the client gets no server.
- One pub/sub channel for each application. One task writes in Redis, in order and in batches, as a leave and a logout cannot wait. Another one listens, in a connection of its own, and opens it again by itself: the one of `redis` needs RESP3 for it.
- A server gives an event to its own browsers first, and ignores it when it comes back. Redis counts the messages of every server, in the script that sends them, so a missing one is noticed, and each server numbers its own, so a repeated one is dropped.
- `send()` waits for Redis for one second at most, and not at all once it is known to be down. It is not an error: with `?`, a payment that was already saved would answer 500. The events wait up to 60 seconds, 10,000 of them or 16 MB, and a whisper never does. `disconnect()` is an error, as it is about security, and its order waits without a limit of time, up to the same 10,000 messages. What is dropped leaves a hole in the count, so the other servers notice it.
- A server that missed something closes its connections, over 5 seconds, with 4200. When nothing was sent while it did not hear, as when the connection falls for a moment, nobody is disconnected. A Redis that comes back without its data, or with an old copy, closes everyone, as nobody can tell what was lost. For that, a server sends nothing while it does not hear: it would take its own messages for lost ones. One way repairs the events, the presence and the access at once, and the version 0.1.0 of the library already knows it. The plan had an event `athenna:missed`, which did less.
- The presence lives in Redis, changed by scripts of Lua, so two servers never announce the same person twice. Who enters or leaves while Redis does not answer is seen in that server alone, and the browsers that saw it start again after it. A server says that it is up every 10 seconds, and after 30 without it another one takes its people out.
- The tests start real servers, and cut or freeze a proxy to Redis.

## Security

- No error and no `{:?}` has the query of a URL, a header or the content of a message.
- A project cannot write the headers that open a WebSocket, nor a line break in a header.
- A message has a limit, 16 MB in the client and 64 KB in the server. A bigger one closes the connection with 1009.
- Only the host of the origin is compared with the one of the request: behind a proxy with TLS that is not in `http.trusted_proxies`, the application sees `http`. A page of the same host without TLS is accepted.

- Redis ignores the number of the database in pub/sub, so the name of the channel comes from the prefix of the store and from `APP_KEY`.
- What a server tells the others is signed with a key derived from `APP_KEY`, so writing in Redis does not send to a browser. The list of a presence channel is not signed.

## Performance and memory

- One task reads and writes each connection. At most 16 messages wait in each direction, and then the sender waits.
- The buffer to read has 16 KB for each connection, where tungstenite uses 128 KB.
- A ping leaves every 30 seconds. A side that is silent for two of them is lost.

- 5,000 connections of the channels take 225 MB in the server, about 45 KB for each one. 50 events for all of them arrive whole, in less than 0.3 seconds, in the same server or in another one. An event for another server takes about 1 millisecond more, and up to 8 while that server is under this load (measured on 2027-01-01, in a Mac with Redis in Docker, and the clients in the same computer).
- Taking 3,000 people of a dead server out of the presence channels takes 0.2 seconds.

## Left out for now

- Keeping the events that a browser lost, as with the streams of Redis. `onReconnect` reads the data again.
- Redis Cluster, which `cache` does not have either.
- Sending an event of the package `event`, or through a queue, to a channel. Both have no code yet.
- A limit of messages in a time for `WebSocket::route()`.
- Compression, WebSocket over HTTP/2, a proxy of `HTTPS_PROXY` and opening again a lost connection.
