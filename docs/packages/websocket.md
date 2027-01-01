# websocket

> Connect to WebSockets, serve them and send messages to channels.

- Crate: `athenna-websocket`
- Crates underneath: tokio-tungstenite for the protocol, rustls and rustls-platform-verifier for the TLS of the client
- Depends on: [common](common.md), and the server on [config](config.md), [http](http.md) and [ioc](ioc.md)
- Guide: [WebSocket Client](../../crates/websocket/guide/websocket.md) and [WebSocket Server](../../crates/websocket/guide/server.md)

The Node.js version has no WebSocket, so nothing is ported.

## Decisions

Approved on 2027-01-01.

- It is a package of its own, and not part of `http`, as in other frameworks. It consumes, serves and has channels, and the three use the same `Socket`.
- The parts, in order: the client, the server, the channels, and the channels of many servers through Redis. The first two are written.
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

## Security

- No error and no `{:?}` has the query of a URL, a header or the content of a message.
- A project cannot write the headers that open a WebSocket, nor a line break in a header.
- A message has a limit, 16 MB in the client and 64 KB in the server. A bigger one closes the connection with 1009.
- Only the host of the origin is compared with the one of the request: behind a proxy with TLS that is not in `http.trusted_proxies`, the application sees `http`. A page of the same host without TLS is accepted.

## Performance and memory

- One task reads and writes each connection. At most 16 messages wait in each direction, and then the sender waits.
- The buffer to read has 16 KB for each connection, where tungstenite uses 128 KB.
- A ping leaves every 30 seconds. A side that is silent for two of them is lost.

## Left out for now

- A limit of messages in a time.
- Compression, WebSocket over HTTP/2, a proxy of `HTTPS_PROXY` and opening again a lost connection.
