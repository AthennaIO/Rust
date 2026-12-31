# HTTP Tests

> **TL;DR** `TestRequest` sends a request to your application in the same process, without
> a port, through the middleware, the validation and the method. Then chain asserts on the
> status, the body, the headers and the cookies.

- [Introduction](#introduction)
- [Making Requests](#making-requests)
    - [Request Headers](#request-headers)
    - [Sending Input](#sending-input)
    - [Uploading Files](#uploading-files)
    - [Cookies and the Session](#cookies-and-the-session)
    - [Following Redirects](#following-redirects)
    - [Redirecting Back](#redirecting-back)
- [Inspecting Responses](#inspecting-responses)
- [Available Assertions](#available-assertions)
    - [Status Assertions](#status-assertions)
    - [Body Assertions](#body-assertions)
    - [Header Assertions](#header-assertions)
    - [Cookie Assertions](#cookie-assertions)
    - [Redirect Assertions](#redirect-assertions)
    - [Session Assertions](#session-assertions)
- [Configuration and Fakes](#configuration-and-fakes)

## Introduction

You may test your routes as a client calls them. `TestRequest` sends a request to your
application in the same process, without a server or a port, and the request goes through
everything a real one does: the middlewares, the validation, the method and the handler of
errors. It comes with the feature `test` of the `athenna` dev-dependency:

```toml
[dev-dependencies]
athenna-framework = { version = "0.1", features = ["http", "test"] }
```

A test of a route sends a request and checks the answer:

```rust standalone_crate
use athenna::prelude::*;

#[athenna::test]
async fn lists_the_orders() {
    Route::get("/orders", async |ctx: Context| {
        ctx.response.send(json!([{ "id": 1, "item": "book" }]))
    });

    let response = TestRequest::new().get("/orders").await;

    response
        .assert_status_code(200)
        .assert_body_contains(json!([{ "item": "book" }]));

    assert_eq!(response.json()[0]["id"], 1);
}
# lists_the_orders();
```

[Testing](../../test/guide/testing.md) shows how to write and run your tests, with
`#[athenna::test]` and `cargo nextest run`.

### Testing Your Routes

The routes of your application live in its [route files](../../core/guide/lifecycle.md#route-files).
`#[athenna::test(http)]` starts the application before the test, as the server does but
without listening: it calls your route files and runs the providers of the server, and
shuts them down after the test. It needs the feature `core` too, as
`features = ["core", "http", "test"]`:

```rust standalone_crate
# use athenna::prelude::*;
#[routes]
pub fn http() {
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
}

#[athenna::test(http)]
async fn the_application_is_up() {
    TestRequest::new().get("/health").await.assert_status_code(200);
}
# the_application_is_up();
```

## Making Requests

`TestRequest::new()` is a client. Its methods `get`, `head`, `options`, `post`, `put`,
`patch` and `delete` each start a request, a `PendingRequest`, which you may change before
`.await` sends it. `.await` gives a `TestResponse`, with the answer and its asserts.

Before each request, the routes are registered, as when the server starts, so a mistake in
your routes fails the test with its message. The request comes from `127.0.0.1`, to the host
`localhost`, with `Sec-Fetch-Site: same-origin`, as a page of your application, so
[CSRF protection](csrf.md#testing) lets it in. When `.await` returns, the terminators and the
log of the request have run too.

A `TestRequest` may send any number of requests. It keeps the cookies of the answers between
them, as a browser, and so do its copies:

| Method | Description |
| --- | --- |
| `TestRequest::new()` | A client without headers or cookies. |
| `authorize(token)` | Sends this `Authorization` header in every request of the client, as `Bearer my-token`. |
| `clear_cookies()` | Forgets the cookies of the answers, as a browser that starts again. Its copies forget them too. |

A `PendingRequest` has these methods:

| Method | Description |
| --- | --- |
| `header(name, value)` | Sends a header. |
| `query(name, value)` | Adds a value to the query of the URL, encoded. |
| `body(value)` | Sends a JSON body, with `Content-Type: application/json`. |
| `payload(bytes)` | Sends a body as it is, as a text. |
| `field(name, value)` | Sends a field of a form, `multipart/form-data`. |
| `file(name, client_name, contents)` | Sends a file of a form, `multipart/form-data`. |
| `cookie(name, value)` | Sends a cookie, encrypted as your application encrypts it. |
| `with_session(values)` | Puts values in the session before the method runs. |
| `from(url)` | Sends the request from a page, as its `Referer`. |
| `follow_redirects()` | Follows the redirects of the answer to the page they lead to. |
| `remote_address(address)` | Sends the request from another address, as `203.0.113.7`. |

### Request Headers

You may send a header with `header()`. The `Authorization` header, which every request of a
logged-in client needs, goes once in `authorize()`:

```rust standalone_crate
# use athenna::prelude::*;
#[athenna::test]
async fn shows_the_language() {
    Route::get("/me", async |ctx: Context| {
        let token = ctx.request.header("Authorization").unwrap_or_default();
        let language = ctx.request.header("Accept-Language").unwrap_or("en");

        ctx.response.send(json!({ "token": token, "language": language }))
    });

    let request = TestRequest::new().authorize("Bearer my-token");

    request
        .get("/me")
        .header("Accept-Language", "pt-BR")
        .await
        .assert_body_deep_equal(json!({ "token": "Bearer my-token", "language": "pt-BR" }));
}
# shows_the_language();
```

### Sending Input

`query()` adds a value to the query, and `body()` sends any value that `serde` writes as JSON.
To send JSON with another `Content-Type`, call `header()` before `body()`. `payload()` sends a
body as it is, so a form of a page, `application/x-www-form-urlencoded`, is a `payload()`
with its `Content-Type`:

```rust standalone_crate
# use athenna::prelude::*;
#[athenna::test]
async fn reads_the_input() -> Result<()> {
    Route::post("/orders", async |ctx: Context| {
        let page: Option<u32> = ctx.request.query("page")?;

        ctx.response.status(201).send(json!({ "page": page, "body": ctx.request.body() }))
    });

    let request = TestRequest::new();

    request
        .post("/orders")
        .query("page", 2)
        .body(json!({ "item": "book", "quantity": 2 }))
        .await
        .assert_status_code(201)
        .assert_body_deep_equal(json!({ "page": 2, "body": { "item": "book", "quantity": 2 } }));

    request
        .post("/orders")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .payload("item=book&quantity=2")
        .await
        .assert_body_contains(json!({ "body": { "item": "book", "quantity": "2" } }));

    Ok(())
}
# reads_the_input();
```

The fields of a form arrive as texts, as a browser sends them.

### Uploading Files

`field()` and `file()` send a form with files, `multipart/form-data`, as a browser does. A file
has the name it had in the computer of the client, and its `Content-Type` comes from the
extension of that name. Send a field twice, or with `[]` in its name, for a list:

```rust standalone_crate
# use athenna::prelude::*;
#[athenna::test]
async fn imports_the_contacts() {
    Route::post("/imports", async |ctx: Context| {
        let name: Option<String> = ctx.request.input("name")?;
        let file = ctx.request.file("contacts");

        ctx.response.send(json!({
            "name": name,
            "file": file.as_ref().map(|file| file.client_name()),
            "size": file.as_ref().map(|file| file.size()),
        }))
    });

    TestRequest::new()
        .post("/imports")
        .field("name", "Ana Lima")
        .file("contacts", "contacts.csv", "name,email\nAna,ana@example.com\n")
        .await
        .assert_body_deep_equal(json!({ "name": "Ana Lima", "file": "contacts.csv", "size": 31 }));
}
# imports_the_contacts();
```

### Cookies and the Session

Each `TestRequest` keeps the cookies that its answers give and sends them back, so a test may
log in and then call a page, as a user does. The cookie of the [session](session.md) is kept
too, so the session lasts from one request to the next:

```rust standalone_crate
# use athenna::prelude::*;
#[athenna::test]
async fn remembers_the_theme() {
#   Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    Route::post("/theme", async |ctx: Context| ctx.response.cookie(("theme", "dark")).send(()));
    Route::get("/theme", async |ctx: Context| {
        ctx.response.send(json!({ "theme": ctx.request.cookie("theme") }))
    });

    let request = TestRequest::new();

    request.post("/theme").await;
    request.get("/theme").await.assert_body_deep_equal(json!({ "theme": "dark" }));

    request.clear_cookies();
    request.get("/theme").await.assert_body_deep_equal(json!({ "theme": null }));
}
# remembers_the_theme();
```

To start with a cookie or with values in the session, send them with `.cookie(name, value)`
and `.with_session(json!({ .. }))`. [Cookies](cookies.md#testing) and
[HTTP Session](session.md#testing) show both, with their asserts.

### Following Redirects

A redirect is an answer as any other, so `assert_redirect_to()` checks where it goes. To check
the page that the user sees at the end, `follow_redirects()` follows the redirects inside your
application with a `GET` and the cookies, as a browser does, up to 20. It stops at a redirect
to another site, and gives it:

```rust standalone_crate
# use athenna::prelude::*;
#[athenna::test]
async fn shows_the_new_order() {
    Route::post("/orders", async |ctx: Context| ctx.response.redirect_to("/orders/7"));
    Route::get("/orders/:id", async |ctx: Context| ctx.response.send(json!({ "id": 7 })));

    let request = TestRequest::new();

    request.post("/orders").await.assert_redirect_to("/orders/7");

    request
        .post("/orders")
        .follow_redirects()
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "id": 7 }));
}
# shows_the_new_order();
```

### Redirecting Back

`from()` tells the request the page it comes from, as its `Referer`, so `redirect_back()` and
a form that fails its validation go back to it. `assert_redirect_back()` checks that the
answer goes there:

```rust standalone_crate
# use athenna::prelude::*;
#[athenna::test]
async fn goes_back_to_the_post() {
    Route::post("/newsletter", async |ctx: Context| ctx.response.redirect_back());

    TestRequest::new()
        .post("/newsletter")
        .from("/blog/welcome")
        .await
        .assert_redirect_back();
}
# goes_back_to_the_post();
```

To test the errors and the old input of a form that goes back, see
[HTTP Session](session.md#testing).

## Inspecting Responses

Besides the asserts, a `TestResponse` gives the answer as it came:

| Method | Returns |
| --- | --- |
| `status()` | The status, as `200`. |
| `headers()` | The headers, as a JSON object with the names in lower case. |
| `header(name)` | A header, in any case, or `None`. |
| `text()` | The body, as a text. |
| `json()` | The body, as JSON, or `null` when it is not JSON. |
| `bytes()` | The body, as bytes, as of a file. |
| `cookie(name)` | The value of a cookie of the answer, decrypted, or `None`. |
| `events()` | The [server-sent events](responses.md#event-streams), each one as `{ "event", "data", "id" }`. |

`.await` reads the whole body of a [streamed response](responses.md#streamed-responses). A body
that an error cut in the middle keeps what arrived, so the test sees it. An event stream that
never ends is read with `take_events()`, which leaves after that many events, as a page that
closes its `EventSource`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/clock", async |ctx: Context| {
    ctx.response
        .event_stream(async |sender| {
            for tick in 1.. {
                sender.send(json!({ "tick": tick })).await?;
            }

            Ok(())
        })
        .await
});

let response = TestRequest::new().get("/clock").take_events(2).await;

assert_eq!(
    response.events(),
    [
        json!({ "event": "message", "data": { "tick": 1 }, "id": null }),
        json!({ "event": "message", "data": { "tick": 2 }, "id": null }),
    ]
);
# }
```

To see an answer while you write a test, `println!("{response:?}")` shows its status and its
body.

## Available Assertions

Each assert gives the answer back, so they chain. When one fails, the test fails with a
message that shows what the answer had, as its body or its headers.

### Status Assertions

| Method | Asserts |
| --- | --- |
| `assert_status_code(status)` | The status is this one. |
| `assert_is_not_status_code(status)` | The status is another one. |

### Body Assertions

The body is read as JSON. A key may have dots, as `address.city`, for a field inside another:

| Method | Asserts |
| --- | --- |
| `assert_body_contains(value)` | The body has these fields and items, among others. An item of a list may be anywhere in the list. |
| `assert_body_not_contains(value)` | The body does not have them. |
| `assert_body_contains_key(key)` | The body has the field. |
| `assert_body_not_contains_key(key)` | The body does not have the field. |
| `assert_body_contains_all_keys([..])` | The body has every one of these fields. |
| `assert_body_not_contains_all_keys([..])` | The body has none of these fields. |
| `assert_body_deep_equal(value)` | The body is exactly this value. |
| `assert_body_not_deep_equal(value)` | The body is another value. |
| `assert_body_is_array()`, `assert_body_is_not_array()` | The body is a JSON list, or is not. |
| `assert_body_is_object()`, `assert_body_is_not_object()` | The body is a JSON object, or is not. |

### Header Assertions

The values are JSON objects with the names in lower case, as `json!({ "x-total": "7" })`:

| Method | Asserts |
| --- | --- |
| `assert_header_contains(values)` | The headers have these names and values, among others. |
| `assert_header_not_contains(values)` | The headers do not have them. |
| `assert_header_deep_equal(values)` | The headers are exactly these. |
| `assert_header_not_deep_equal(values)` | The headers are others. |
| `assert_header_contains_key(name)` | The answer has the header, in any case. |
| `assert_header_not_contains_key(name)` | The answer does not have the header. |
| `assert_header_contains_all_keys([..])` | The answer has every one of these headers. |
| `assert_header_not_contains_all_keys([..])` | The answer misses at least one of these headers. |

Every answer also has the headers of security, of the rate limit and the id of the request,
so `assert_header_deep_equal` is only for an answer with them turned off.

### Cookie Assertions

| Method | Asserts |
| --- | --- |
| `assert_cookie(name, value)` | The answer gives the cookie with this value, decrypted. |
| `assert_cookie_expired(name)` | The answer deletes the cookie. |
| `assert_cookie_present(name)` | The answer gives the cookie, of any value. |
| `assert_cookie_missing(name)` | The answer does not give the cookie. |

### Redirect Assertions

| Method | Asserts |
| --- | --- |
| `assert_redirect_to(url)` | The answer redirects to the URL, as `/dashboard`. |
| `assert_redirect_back()` | The answer redirects to the page of `from()`. |
| `assert_redirect_back_with_errors(&[..])` | A form goes back to the page of `from()`, with errors of these fields. It reads the session, so the route needs the `session` middleware. |
| `assert_redirect_back_without_errors()` | The answer goes back to the page of `from()`, without errors. It reads the session too. |

### Session Assertions

These read the session after the request, flashed values too, with dots for a value inside
another. They need a route with the `session` middleware, and fail with a message that says
so on a route without it:

| Method | Asserts |
| --- | --- |
| `assert_session_has(key, value)` | The session has the value. |
| `assert_session_present(key)` | The session has the key, of any value. |
| `assert_session_missing(key)` | The session does not have the key. |
| `assert_session_where(key, check)` | A closure accepts the value, as a type. |
| `assert_session_has_input(key, value)` | What the user typed in a form goes back to it. |
| `assert_session_missing_input(key)` | A field of a form does not go back to it, as a password. |

## Configuration and Fakes

`#[athenna::test]` sets `APP_ENV` to `test` and reads your `.env.test` file. Inside a test,
`Config::set()` changes one value of the configuration, as in
[Configuration in Tests](../../config/guide/configuration.md#configuration-in-tests), and a
fake answers what your routes ask of other services, as in
[Mocks and Fakes](../../test/guide/testing.md#mocks-and-fakes). The route sees them as the
rest of your application does. This example also needs the feature `http-client`, for
`HttpClient`:

```rust standalone_crate
# use athenna::prelude::*;
#[athenna::test]
async fn shows_the_rate() -> Result<()> {
    Config::set("http.rate_limit.enabled", false)?;
    HttpClient::fake().with("api.example.com/rates/*", json!({ "rate": 5.4 }));

    Route::get("/rates/:currency", async |ctx: Context| {
        let currency: String = ctx.request.param("currency")?;
        let rate: Value = HttpClient::get(format!("https://api.example.com/rates/{currency}"))
            .await?
            .json()?;

        ctx.response.send(rate)
    });

    TestRequest::new()
        .get("/rates/brl")
        .await
        .assert_body_deep_equal(json!({ "rate": 5.4 }))
        .assert_header_not_contains_key("x-ratelimit-limit");

    Ok(())
}
# shows_the_rate();
```

Run your tests with `cargo nextest run`, which gives each test its own process, so a change
of the configuration or a fake never reaches another test.
