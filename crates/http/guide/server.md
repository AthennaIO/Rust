# HTTP Server

> **TL;DR** The `serve` command starts the server, with limits for sizes and times already
> on. It stops gracefully, writes each request to the log and gives it an id. Behind a
> proxy, say which ones you trust.

- [Introduction](#introduction)
- [Starting the Server](#starting-the-server)
    - [Host and Port](#host-and-port)
- [Stopping the Server](#stopping-the-server)
- [Configuration](#configuration)
    - [Limits](#limits)
    - [Uploads](#uploads)
    - [Other Sections](#other-sections)
- [The Request Log](#the-request-log)
- [The Request ID](#the-request-id)
- [Trusted Proxies](#trusted-proxies)
    - [Trusted Hosts](#trusted-hosts)
- [Listing the Routes](#listing-the-routes)

## Introduction

The HTTP server of Athenna answers the routes of your application. Its limits are on by
default, for the size of bodies and headers and for the time of each request, and it stops
gracefully, waiting for the requests in the middle. Its settings live in the section `http`
of the [configuration](../../config/guide/configuration.md).

## Starting the Server

`Server::listen()` gives a `Listen`, and `.await` starts the server and gives its address
once it listens. The server answers in the background, on the runtime of tokio that started
it, so your program has to keep running while the server answers:

```rust standalone_crate,no_run
use athenna::prelude::*;

# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
Route::get("/health", async |ctx: Context| ctx.response.send("ok"));

let address = Server::listen().await?;

println!("Listening on http://{address}");

std::future::pending::<()>().await;
# Ok(())
# }
```

Before it listens, the server checks every route, so `listen()` fails with an
`E_ROUTE_DEFINITION` error that lists the mistakes of the routes, as two routes with the
same method and path. It also fails with `E_SERVER_LISTENING` when the server already
listens, and with `E_SERVER_LISTEN` when the address cannot be used, as a port that another
program has.

The server speaks plain HTTP. In production, a proxy or a load balancer in front of it
usually receives the HTTPS, so tell Athenna to [trust it](#trusted-proxies).

### Host and Port

The server listens on the `HOST` and the `PORT` of your `.env` file, `0.0.0.0` and `3000`
without them. You may choose others with `.host()` and `.port()`, where the port 0 takes a
free one:

```rust standalone_crate,no_run
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
let address = Server::listen().host("127.0.0.1").port(0).await?;

assert_eq!(Server::get_port(), Some(address.port()));
# Ok(())
# }
```

| Method | Description |
| --- | --- |
| `Server::is_listening()` | Tells if the server listens. |
| `Server::get_host()` | The host that it listens on, as given to `listen()`. |
| `Server::get_port()` | The port that it listens on, the free one of the port 0 too. |
| `Server::get_address_info()` | The whole address, as a `SocketAddr`. |

The last three are `None` while the server does not listen.

## Stopping the Server

`Server::close()` stops the server gracefully. It takes no new connection, waits for the
requests in the middle, their [terminators](middleware.md#terminators) and their logs, and
then closes the connections, waiting at most `http.shutdown_timeout`, 10 seconds by default.
Your application calls it when it decides to stop, as when the system asks it to:

```rust standalone_crate,no_run
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
Server::listen().await?;

// The application runs until it decides to stop.

Server::close().await;

assert!(!Server::is_listening());
# Ok(())
# }
```

`close()` does nothing when the server does not listen. A method that is still running when
the time ends goes on until it returns, but its client no longer receives the answer.

## Configuration

The server reads the section `http`, the struct `HttpConfig`. You may change it with a
`#[config]` function that returns the section, and keep the defaults of what you do not
change:

```rust standalone_crate
# use athenna::prelude::*;
#[config]
fn http() -> HttpConfig {
    HttpConfig {
        body_limit: 5.megabytes(),
        timeout: Some(60.seconds()),
        trusted_proxies: vec!["10.0.0.0/8".to_string()],
        ..HttpConfig::default()
    }
}
#
# assert_eq!(Config::get::<HttpConfig>().body_limit, 5 * 1024 * 1024);
```

In your tests, `Config::set()` changes one value, as `Config::set("http.body_limit",
1.megabytes())`.

### Limits

The limits protect the server from clients that send too much, or too slowly:

| Key | Default | Description |
| --- | --- | --- |
| `body_limit` | 1 MB | The biggest body read into memory, as a JSON, a form or a text. A bigger one answers 413. |
| `timeout` | 30 seconds | How long the middleware and the method of a request may take. A slower request answers 503 `E_TIMEOUT`, and its method stops. `None` is no limit. |
| `body_timeout` | 60 seconds | How long a body may take for each 16 KB, on average. A slower body answers 408. `None` is no limit. |
| `max_headers` | 100 | The most headers of a request. More answer 431. |
| `max_header_size` | 16 KB | The biggest size of the headers of a request. A bigger one answers 431. |
| `header_timeout` | 30 seconds | How long a client has to send the headers, before the connection closes. |
| `max_param_length` | 100 | The most characters of a parameter of the path. A longer one answers 414. |
| `shutdown_timeout` | 10 seconds | How long `Server::close()` waits for the requests in the middle. |

The body is read before the middleware run, so a body too big answers 413 without running
any of them. A route may change its own limits with `.body_limit()`, `.upload_limit()` and
`.timeout()`, as `.timeout(None)` for a report that takes long: see [Routing](routing.md).

### Uploads

The forms with files, `multipart/form-data`, have limits of their own, in `http.uploads`.
Each file goes to a temporary file, not to memory, and is deleted at the end of its
request:

| Key | Default | Description |
| --- | --- | --- |
| `uploads.enabled` | `true` | Read the forms with files. Off, they answer 415. |
| `uploads.limit` | 16 MB | The biggest form, with its files. A bigger one answers 413. A route changes it with `.upload_limit()`. |
| `uploads.max_files` | 20 | The most files of a form. More answer 413. |
| `uploads.max_fields` | 1000 | The most fields of a form, besides its files. More answer 413. |
| `uploads.dir` | The folder of the system | The folder of the temporary files. |

The texts of the fields of a form, with their names, also fit in the `body_limit` of the
route.

### Other Sections

The section `http` also has these parts, explained in their own pages:

| Key | Page |
| --- | --- |
| `http.cors`, `http.helmet` | [CORS and Security Headers](security-headers.md) |
| `http.rate_limit` | [Rate Limiting](rate-limiting.md) |
| `http.cookies` | [Cookies](cookies.md) |
| `http.session` | [HTTP Session](session.md) |
| `http.signed_urls` | [URL Generation](urls.md#ignoring-query-parameters) |
| `http.swagger` | [OpenAPI and Swagger](openapi.md) |
| `http.logger` | [The Request Log](#the-request-log), and [Logging Errors](errors.md#logging-errors) |

`http.static_files` serves the files of your `public` folder, under the path `/public`, when
no route has the path.

## The Request Log

After each answer, Athenna writes the request to the log channel `request`: its method, URL,
status, duration, parameters, query, headers and body, the headers and the body of the
answer, and [`ctx.data`](middleware.md#sharing-data-with-the-method). The fields of
`logging.hidden`, as `password` and `authorization`, are written as `***`, and bodies of
bytes and files are left out.

Without a channel `request` in your [logging configuration](../../logger/guide/logging.md),
the requests go to the terminal, with the
[`request` formatter](../../logger/guide/logging.md#available-formatters). You may turn the
log off, or leave some paths out, where `*` is any text:

| Key | Default | Description |
| --- | --- | --- |
| `logger.enabled` | `LOG_HTTP`, `true` | Write each request to the log. |
| `logger.channel` | `request` | The channel of the log of each request. |
| `logger.ignore_paths` | None | The paths that are not written, as `/health` or `/public/*`. `["*"]` writes none. |

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.logger.ignore_paths", ["/health", "/public/*"])?;
# Ok(())
# }
```

Each request also runs in a span `request`, with its `id`, `method`, `path` and `route`, so
every log written while it runs, in its middleware, its method and its terminators, has
them in its [context](../../logger/guide/logging.md#contextual-information).

## The Request ID

Each request has an id, a UUID, that `ctx.request.id()` gives. Every answer sends it in the
`X-Request-Id` header, errors too, so a client that reports a problem can say which request
it was:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders", async |ctx: Context| {
    ctx.response.send(json!({ "request": ctx.request.id() }))
});

let response = TestRequest::new().get("/orders").await;
let id = response.header("x-request-id").unwrap_or_default();

assert_eq!(response.json()["request"], id);
# }
```

| Key | Default | Description |
| --- | --- | --- |
| `request_id.header` | `X-Request-Id` | The header of the id. |
| `request_id.echo` | `true` | Send the id in every answer. An answer that already has the header keeps its own. |
| `request_id.use_header` | `true` | Keep the id that a [trusted proxy](#trusted-proxies) sends in the header, of 1 to 128 visible characters. |

Any other request receives a new id, so a client never chooses its own.

## Trusted Proxies

A proxy in front of your application sends the address of the client in `X-Forwarded-For`,
and the protocol and the host that the client used in `X-Forwarded-Proto`,
`X-Forwarded-Host` and `X-Forwarded-Port`. Anybody may send these headers, so Athenna only
believes them when the request came from a proxy of `http.trusted_proxies`: an address, as
`10.0.0.1`, a network, as `10.0.0.0/8`, or `*` for whichever one connects. From any other
address, the headers are removed, and `ctx.request.ip()` is the address of the connection:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
Config::set("http.trusted_proxies", ["10.0.0.0/8"])?;

Route::get("/whoami", async |ctx: Context| {
    ctx.response.send(json!({ "ip": ctx.request.ip(), "protocol": ctx.request.protocol() }))
});

TestRequest::new()
    .get("/whoami")
    .remote_address("10.0.0.5")
    .header("X-Forwarded-For", "203.0.113.7")
    .header("X-Forwarded-Proto", "https")
    .await
    .assert_body_deep_equal(json!({ "ip": "203.0.113.7", "protocol": "https" }));
# Ok(())
# }
```

Athenna reads `X-Forwarded-For` from the right: the client is the first address that is not
of a trusted proxy. With `*`, only the proxy that connected is skipped. The methods
`ip()`, `protocol()`, `hostname()` and `port()` of the request follow these headers.

`http.trusted_forwarded_headers` lists the headers that a trusted proxy may send, the four
above by default. Remove `X-Forwarded-Host` from it when your proxy passes the one of the
client along.

> [!WARNING]
> Behind a proxy that you do not trust, every client has the address of the proxy, so the
> [rate limit](rate-limiting.md) counts all of them as one.

### Trusted Hosts

Outside the environments `local`, `development` and `test`, the application only answers
its own hosts: the host of your `APP_URL` and its subdomains. Another host answers 400. You
may list them yourself in `http.trusted_hosts`, where `*.example.com` is any subdomain of
`example.com`, and `*` any host:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.trusted_hosts", ["example.com", "*.example.com"])?;
# Ok(())
# }
```

## Listing the Routes

`Server::get_routes()` gives the routes as text, one in each line, with their methods,
their path and their name:

```rust standalone_crate
# use athenna::prelude::*;
Route::get("/orders/:id", async |ctx: Context| ctx.response.send(json!({}))).name("orders.show");

assert_eq!(Server::get_routes(), "GET, HEAD /orders/:id (orders.show)\n");
```

The `route:list` command shows them in a table, and `cargo artisan route:list -v` with the
[middleware](middleware.md#listing-the-middleware-of-each-route) of each one. See
[Routing](routing.md) for the rest.
