# websocket

> Connect to WebSockets, serve them and send messages to channels.

- Crate: `athenna-websocket`
- Crates underneath: tokio-tungstenite for the protocol, rustls and rustls-platform-verifier for the TLS of the client
- Depends on: [common](common.md). The server will depend on [http](http.md)
- Guide: [WebSocket Client](../../crates/websocket/guide/websocket.md)

The Node.js version has no WebSocket, so nothing is ported.

## Decisions

Approved on 2027-01-01.

- It is a package of its own, and not part of `http`, as in other frameworks. It consumes, serves and has channels, and the three use the same `Socket`.
- The parts, in order: the client, the server, the channels, and the channels of many servers through Redis. Only the first is written.
- The server will run in the port and in the process of `http`, with routes of its own. The middlewares refuse before the connection opens. Only the site itself may connect from a browser, unless the configuration allows other origins.
- A browser opens a connection with its session, or with a signed URL of a short life when it has a token, and each channel has an authorization of its own.
- The channels speak the protocol of Pusher, and the browser uses a JavaScript library of Athenna.

### Client

- `WebSocket::connect(url)` has its options after the call and opens with `.await`. It fails for a URL that is not `ws` or `wss`, and for one with a user or a password.
- The certificates are the ones that the system trusts, as in `HttpClient`.
- A connection that is lost does not open again by itself: the token of a URL may work only once, and only the project knows what to send again.
- `close()` uses the code 1000 and `close_with(code, reason)` one of the project. `close_code()` gives the codes of the browser: 1005 without a code and 1006 for a lost connection, also when the other side hangs up without answering a close.
- `receive()` gives `None` after a close, whatever its code, and fails once when the connection is lost.
- `text()` and `json()` also read a binary message, as some services send JSON in one.
- The limits are options of each connection. A section of the configuration comes with the server.
- A socket dropped without `close()` closes by itself in its task, and the shutdown of the application does not wait for it.
- `WebSocket::fake()` answers in memory, through the same protocol.

## Security

- No error and no `{:?}` has the query of a URL, a header or the content of a message.
- A project cannot write the headers that open a WebSocket, nor a line break in a header.
- A message has a limit, 16 MB in the client. A bigger one closes the connection with 1009.

## Performance and memory

- One task reads and writes each connection. At most 16 messages wait in each direction, and then the sender waits.
- The buffer to read has 16 KB for each connection, where tungstenite uses 128 KB.
- A ping leaves every 30 seconds. A side that is silent for two of them is lost.

## Left out for now

- Compression, WebSocket over HTTP/2, a proxy of `HTTPS_PROXY` and opening again a lost connection.
