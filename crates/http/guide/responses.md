# HTTP Responses

> **TL;DR** Every method returns `Result<Response>`, and `ctx.response.send()` writes it:
> a text goes as text, and any other value as JSON. The same object answers views, files,
> redirects and streams.

- [Introduction](#introduction)
- [Creating Responses](#creating-responses)
    - [Strings and JSON](#strings-and-json)
    - [HTML and Bytes](#html-and-bytes)
    - [Status Codes](#status-codes)
    - [Headers](#headers)
    - [Response Types](#response-types)
- [Redirects](#redirects)
    - [Redirecting to Named Routes](#redirecting-to-named-routes)
    - [Redirecting Back](#redirecting-back)
- [Views](#views)
- [Files](#files)
    - [File Downloads](#file-downloads)
- [Static Files](#static-files)
    - [Cache Headers](#cache-headers)
    - [Dotfiles](#dotfiles)
- [Streamed Responses](#streamed-responses)
    - [Event Streams](#event-streams)
    - [Streamed JSON](#streamed-json)
    - [Streamed Downloads](#streamed-downloads)
    - [Errors and Clients That Leave](#errors-and-clients-that-leave)
- [Cookies](#cookies)
- [Reading the Response](#reading-the-response)

## Introduction

Every method returns a `Result<Response>`, and `ctx.response` gives it: you choose the status
and the headers, then `send()` writes the body and returns the response, ready to return:

```rust
use athenna::prelude::*;

async fn store(ctx: Context) -> Result<Response> {
    ctx.response
        .status(201)
        .header("Location", "/orders/7")
        .send(json!({ "id": 7 }))
}
```

An error that your method returns becomes the response too, through the
[handler of errors](errors.md).

The first answer stays: after `send()`, or any other method that answers, `send()` and
`status()` change nothing. `header()` still writes until the answer leaves for the client, so
a [middleware](middleware.md) may add one after `ctx.next()`.

## Creating Responses

### Strings and JSON

`send()` takes any value that `serde` writes. A text answers `text/plain`, and any other value
JSON, `application/json`:

```rust
# use athenna::prelude::*;
use serde::Serialize;

#[derive(Serialize)]
pub struct Order {
    pub id: u64,
    pub total: f64,
}

async fn show(ctx: Context) -> Result<Response> {
    ctx.response.send(Order { id: 7, total: 42.5 })
}

async fn health(ctx: Context) -> Result<Response> {
    ctx.response.send("ok")
}
```

`()` and `None` answer an empty body, as for a 204, and a method that returns
`Ok(ctx.response)` without `send()` answers its status with an empty body. A `Content-Type`
that you wrote with `header()` stays, as `application/vnd.api+json`. `send()` only fails when
the value cannot become JSON, as a map whose keys are not texts:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders/:id", async |ctx: Context| ctx.response.send(json!({ "id": 7 })));
Route::get("/health", async |ctx: Context| ctx.response.send("ok"));

let request = TestRequest::new();

request
    .get("/orders/7")
    .await
    .assert_header_contains(json!({ "content-type": "application/json; charset=utf-8" }))
    .assert_body_deep_equal(json!({ "id": 7 }));
assert_eq!(request.get("/health").await.text(), "ok");
# }
```

### HTML and Bytes

`html()` answers HTML, and `send_bytes()` answers bytes with their type, as a PDF made in
memory. `send()` would write bytes as a JSON list of numbers:

```rust
# use athenna::prelude::*;
async fn home(ctx: Context) -> Result<Response> {
    ctx.response.html("<h1>Hello, Ana!</h1>")
}

async fn report(ctx: Context) -> Result<Response> {
    let pdf: Vec<u8> = b"%PDF-1.7".to_vec();

    ctx.response.send_bytes(pdf, "application/pdf")
}
```

A page written in a template is a [view](#views).

### Status Codes

`status()` chooses the status, 200 without it. A number that is not a status of HTTP fails
the request with a 500:

```rust
# use athenna::prelude::*;
async fn delete(ctx: Context) -> Result<Response> {
    ctx.response.status(204).send(())
}
```

The errors of HTTP, as `NotFoundException::new("No such order.")`, answer with their own
status when your method returns them: see [HTTP Errors](errors.md).

### Headers

`header()` writes a header and returns the response, so you may chain them. The value is
anything that `Display` writes:

```rust
# use athenna::prelude::*;
async fn index(ctx: Context) -> Result<Response> {
    ctx.response
        .header("X-Total", 42)
        .header("Cache-Control", "no-store");

    ctx.response.send(json!([]))
}
```

| Method | Description |
| --- | --- |
| `header(name, value)` | Writes a header, in the place of one with the same name. `Set-Cookie` is added to the others. |
| `safe_header(name, value)` | Writes a header only when the answer does not have it yet. |
| `has_header(name)` | Tells if the answer has the header, without a difference of case. |
| `remove_header(name)` | Removes a header. |

A name or a value that cannot be a header, as a value with a line break, fails the request
with a 500, so a header never carries another one. The headers of security of each answer,
and `ctx.response.helmet()`, which changes them for one answer, are on the
[CORS and Security Headers](security-headers.md) page.

### Response Types

When the [`RouteSchema`](requests.md#typed-requests) of a route gives the type of an answer,
as `#[response(200, body = PublicUser)]`, `send()` passes the body through it: a field that
the type does not have stays out, so a field as `password_hash` never leaves by mistake:

```rust standalone_crate
# use athenna::prelude::*;
use serde::Serialize;

/// A user, as everybody may see it.
#[derive(Serialize, Schema)]
pub struct PublicUser {
    pub id: u64,
    pub name: String,
}

#[derive(RouteSchema)]
#[response(200, body = PublicUser)]
pub struct ShowUser;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/users/:id", async |ctx: Context<ShowUser>| {
    ctx.response.send(json!({ "id": 7, "name": "Ana", "password_hash": "..." }))
});

TestRequest::new()
    .get("/users/7")
    .await
    .assert_body_deep_equal(json!({ "id": 7, "name": "Ana" }));
# }
```

A status finds the type of its own, then the one of its range, as `"4xx"`, then `default`.
A body that does not fit the type, as one without a field that the type requires, is sent
as it is. It covers every `send()` of the route, of its middlewares and of the handler of
errors, while HTML, bytes and files pass untouched. The same types describe the answers of
the route in the [OpenAPI document](openapi.md).

## Redirects

`redirect_to()` answers a redirect, a 302, or the status of `status()` when it is one of a
redirect, as 301:

```rust
# use athenna::prelude::*;
async fn store(ctx: Context) -> Result<Response> {
    ctx.response.redirect_to("/orders")
}

async fn old_page(ctx: Context) -> Result<Response> {
    ctx.response.status(301).redirect_to("/orders")
}
```

A route that only redirects may be written with `Route::redirect()`, which answers `GET` and
`HEAD`:

```rust
# use athenna::prelude::*;
Route::redirect("/docs", "https://example.com/docs", 301);
```

To show a message on the next page, [flash](session.md#flash-data) it to the session before
the redirect.

### Redirecting to Named Routes

You may build the URL of a named route with [`Route::url()`](urls.md#urls-for-named-routes),
so the redirect follows the route when its path changes. Inside a request, the URL has the
protocol and the host of the request:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders/:id", async |ctx: Context| ctx.response.send(())).name("orders.show");
Route::post("/orders", async |ctx: Context| {
    let url = Route::url("orders.show", json!({ "id": 7 }))?;

    ctx.response.status(303).redirect_to(&url)
});

TestRequest::new()
    .post("/orders")
    .await
    .assert_status_code(303)
    .assert_redirect_to("/orders/7");
# }
```

### Redirecting Back

`redirect_back()` sends the user back to the page they came from, with a 302: the `Referer`
of the request, or else the last page that the session saw, when they are pages of your
application, or else `/`. A `Referer` of another site is never followed, so nobody sends
your users away from your application:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
Route::post("/newsletter", async |ctx: Context| {
    ctx.session.flash("status", "Subscribed!")?;

    ctx.response.redirect_back()
})
.middleware("session");

TestRequest::new()
    .post("/newsletter")
    .from("/blog")
    .await
    .assert_redirect_back()
    .assert_session_has("status", "Subscribed!");
# }
```

A form that fails its validation goes back the same way: see
[Redirecting Back](session.md#redirecting-back).

## Views

`view()` renders a template of `resources/views` and answers it as HTML. The
[Views](../../view/guide/views.md) page shows how to write them:

```html
<!-- resources/views/welcome.edge -->
<h1>Hello, {{ name }}!</h1>
```

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# View::create_template("welcome", "<h1>Hello, {{ name }}!</h1>");
Route::get("/welcome", async |ctx: Context| {
    ctx.response.view("welcome", json!({ "name": "Ana" })).await
});

let page = TestRequest::new().get("/welcome").await;

page.assert_header_contains(json!({ "content-type": "text/html; charset=utf-8" }));
assert_eq!(page.text(), "<h1>Hello, Ana!</h1>");
# }
```

`Route::view("/welcome", "welcome", json!({ "name": "Ana" }))` answers a view without a
method.

On a route with a [session](session.md), when the data is a JSON object, the view also
receives `csrf_token`, the token of [CSRF](csrf.md), and `csrf_field`, the hidden field of a
form with it, written `{{{ csrf_field }}}` as it is HTML. It receives `errors` and `old` too,
which have the messages of each field and what the user typed after a form that failed its
validation, as the [Validation Errors and Old Input](session.md#validation-errors-and-old-input)
page shows. A key that your data already has keeps its value:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
# View::create_template("orders/create", r#"<form method="POST">{{{ csrf_field }}}</form>"#);
Route::get("/orders/create", async |ctx: Context| {
    ctx.response.view("orders/create", json!({})).await
})
.middleware("session");

let page = TestRequest::new().get("/orders/create").await;

assert!(page.text().contains(r#"<input type="hidden" name="_token""#));
# }
```

## Files

`send_file()` answers a file of `public/`, read as it goes, so a big file never stays in
memory. Its `Content-Type` comes from its extension, and `.root()` reads it from another
folder:

```rust
# use athenna::prelude::*;
async fn terms(ctx: Context) -> Result<Response> {
    ctx.response.send_file("terms.pdf").await // `public/terms.pdf`
}

async fn report(ctx: Context) -> Result<Response> {
    ctx.response.send_file("monthly.csv").root(Path::storage("reports")).await
}
```

A path never leaves its folder: one with `..` answers 404, as a file that does not exist.
An absolute path without `.root()` is read as it is, so never build one from what the user
sent:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
# File::with_content(Path::storage("reports/monthly.csv"), "name,total\nAna,42\n").load().await?;
Route::get("/reports/:name", async |ctx: Context| {
    let name: String = ctx.request.param("name")?;

    ctx.response.send_file(name).root(Path::storage("reports")).await
});

let request = TestRequest::new();
let report = request.get("/reports/monthly.csv").await;

report.assert_header_contains(json!({ "content-type": "text/csv; charset=utf-8" }));
assert_eq!(report.text(), "name,total\nAna,42\n");
request.get("/reports/..%2Fsecrets.txt").await.assert_status_code(404);
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

### File Downloads

`download()` answers a file that the browser saves, with the name that it saves it with, in
`Content-Disposition`. A name that is not ASCII is written so every browser reads it:

```rust
# use athenna::prelude::*;
async fn invoice(ctx: Context) -> Result<Response> {
    let id: u64 = ctx.request.param("id")?;

    ctx.response
        .download(format!("invoices/{id}.pdf"), "invoice.pdf")
        .root(Path::storage(""))
        .await
}
```

`send_file()` and `download()` give a `SendFile`, which sends nothing until `.await`.
A file of a disk of storage, as S3, goes to the browser with a
[signed URL](../../storage/guide/storage.md#signed-urls), or through a disk that is
[served over HTTP](../../storage/guide/storage.md#serving-files-over-http).

## Static Files

The files of `public/` answer the paths under `/public` that no route has, so
`public/build/app.js` answers `GET /public/build/app.js`. A route with the same path wins,
also one with `*`, and a file wins over the fallback route. Only `GET` and `HEAD` read them,
and the global middlewares run for them too.

Each file has an `ETag` and a `Last-Modified`, so a browser that already has it receives a
304, and `Accept-Ranges`, so a video plays from any point. A folder answers its `index.html`.
A path with `..` answers 404, and a link that leaves the folder is never followed:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_public(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
# File::with_content(Path::public("build/app.js"), "console.log('Ana')").load().await?;
let request = TestRequest::new();
let script = request.get("/public/build/app.js").await;

script
    .assert_status_code(200)
    .assert_header_contains(json!({ "cache-control": "public, max-age=0" }))
    .assert_header_contains_key("etag");
assert_eq!(script.text(), "console.log('Ana')");

let etag = script.header("etag").unwrap_or_default().to_string();

request
    .get("/public/build/app.js")
    .header("If-None-Match", etag)
    .await
    .assert_status_code(304);
# Folder::safe_remove(Path::public("")).await?;
# Ok(())
# }
```

They read `http.static_files`, the `HttpStaticFiles` of the configuration:

| Key | Default | Description |
| --- | --- | --- |
| `enabled` | `true` | Serve the files. |
| `root` | `Path::public()` | The folder of the files. |
| `prefix` | `/public` | Where the files start in the URL. `/` serves `public/app.js` at `/app.js`. |
| `dotfiles` | `Dotfiles::Allow` | What happens to a path with a part that starts with a dot. |
| `cache` | None | The `Cache-Control` of the files whose path matches a pattern. |

The disks of storage with a `mount` are served after the routes and the files of `public/`:
see [Serving Files Over HTTP](../../storage/guide/storage.md#serving-files-over-http).

### Cache Headers

`http.static_files.cache` gives a `Cache-Control` to the files whose path inside the folder
matches a pattern, where `*` is any text. The first pattern that matches wins, and the other
files have `public, max-age=0`. `CacheHeaders` writes the directives:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_public(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
# File::with_content(Path::public("build/app.css"), "body{}").load().await?;
Config::set(
    "http.static_files.cache",
    vec![("/build/*", CacheHeaders::new().public().max_age(365.days()).immutable())],
)?;

TestRequest::new()
    .get("/public/build/app.css")
    .await
    .assert_header_contains(json!({ "cache-control": "public, max-age=31536000, immutable" }));
# Folder::safe_remove(Path::public("")).await?;
# Ok(())
# }
```

| Method | Directive |
| --- | --- |
| `public()` | `public`: any cache may keep the file, a CDN too. |
| `private()` | `private`: only the browser may keep it. |
| `no_cache()` | `no-cache`: ask the server before using a kept copy. |
| `no_store()` | `no-store`: keep it nowhere. |
| `must_revalidate()` | `must-revalidate`: ask the server once the copy is old. |
| `immutable()` | `immutable`: the file never changes, as one with a hash in its name. |
| `max_age(span)` | `max-age`: how long the copy is new. |
| `s_maxage(span)` | `s-maxage`: how long the copy is new in a shared cache, as a CDN. |

### Dotfiles

A path with a part that starts with a dot, as `/public/.well-known/security.txt`, is served as
any other, as what you put in the folder is meant to be served. `http.static_files.dotfiles`
changes it: `Dotfiles::Deny` answers 403 for all of them, and `Dotfiles::Ignore` answers as
if they did not exist, so the routes, or a 404, answer them:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.static_files.dotfiles", Dotfiles::Deny)?;
# Ok(())
# }
```

## Streamed Responses

A streamed response sends its body in pieces, as they are made, so the browser shows the
first words of a long answer, as the text of an AI, before the last one exists. `stream()`
takes a closure that receives a sender, and each `send()` goes to the browser at once:

```rust
# use athenna::prelude::*;
async fn chat(ctx: Context) -> Result<Response> {
    ctx.response
        .stream(async |sender| {
            for word in ["Hello", ", ", "Ana"] {
                sender.send(word).await?;
                sleep(100.milliseconds()).await;
            }

            Ok(())
        })
        .await
}
```

The closure runs after your method returns, when the server begins to send the body, so the
status and the headers are already decided. Its `Content-Type` is `text/plain; charset=utf-8`, and
`.content_type()` changes it. When the pieces already are a stream, `stream_from()` sends
them as they arrive:

```rust
# use athenna::prelude::*;
use athenna::stream;

async fn summary(ctx: Context) -> Result<Response> {
    let pieces = stream::iter(["# Summary\n", "Everything was sent."]);

    ctx.response.stream_from(pieces).content_type("text/markdown").await
}
```

The closure only reads what it takes, as a method of a controller does with its services:
clone what it needs before it, with `let orders = self.orders.clone();`, and move it in
with `async move |sender|`. The session was saved before the body, so the closure can
neither read nor change it, and the uploaded files of the request were already removed.

A streamed response has no `Content-Length`, and `X-Accel-Buffering: no` asks a proxy as
Nginx to pass each piece at once. The `timeout()` of a route counts your method alone, never
the time of the body. A `HEAD` request and a response that was already given never start the
closure, and the [interceptors](middleware.md) leave the body as it is.

### Event Streams

`event_stream()` sends [server-sent events](https://html.spec.whatwg.org/multipage/server-sent-events.html),
which a page reads with `EventSource`, as a progress bar or a feed that is updated live. A
value without a name arrives as a `message`; a text goes as it is, and any other value as
JSON:

```rust
# use athenna::prelude::*;
use athenna::http::sse::Event;

async fn import(ctx: Context) -> Result<Response> {
    ctx.response
        .event_stream(async |sender| {
            for percent in [25, 50, 75, 100] {
                sender.send(json!({ "percent": percent })).await?;
            }

            sender.send(Event::new("done", "The import finished.")).await
        })
        .end_with(Event::new("end", "")) // after the last event, when the closure ends
        .await
}
```

The page listens for each name:

```js
const source = new EventSource('/import')

source.onmessage = event => console.log(JSON.parse(event.data).percent)
source.addEventListener('done', () => source.close())
```

`Event::id()` gives an event an id. A browser that reconnects sends the last one it received
in the header `Last-Event-ID`, so the stream may go on after it. A quiet stream sends a
comment every 15 seconds, so a proxy keeps its connection open; `.keep_alive()` changes the
time. A name or an id with a line break would start another event, so it goes to the
[handler of errors](errors.md) and the event is skipped.

`event_stream_from()` sends the events of a stream, and `Server::close()` ends every event
stream at once, without the end event, so a browser reconnects to another server. A stream of
another kind may run until `http.shutdown_timeout`.

### Streamed JSON

`json_stream()` writes a JSON list one item at a time, and `.key()` puts it inside an
object. It only saves memory when the items come from a source that reads them as it goes,
as the cursor of a database: a list already loaded is better sent with `send()`:

```rust
# use athenna::prelude::*;
use athenna::stream::{self, StreamExt};

async fn export(ctx: Context) -> Result<Response> {
    let orders = stream::iter(1..=3).map(|id| json!({ "id": id }));

    ctx.response.json_stream(orders).key("orders").await // {"orders":[{"id":1},…]}
}
```

`try_json_stream()` takes a stream of `Result`, so a source that may fail in the middle, as
a database, cuts the list at its error. The module `athenna::stream` has what builds and
changes streams: `stream::iter()`, the methods of `StreamExt`, and the macro `stream!`, which
writes one with `yield`.

### Streamed Downloads

`download_stream()` sends a file that the browser saves, built as it goes, as a CSV of many
rows. Its `Content-Type` comes from the name, and `.content_type()` changes it:

```rust
# use athenna::prelude::*;
# use athenna::stream;
async fn users(ctx: Context) -> Result<Response> {
    let rows = stream::iter(["name,email\n", "Ana,ana@example.com\n"]);

    ctx.response.download_stream("users.csv", rows).await
}
```

`try_download_stream()` takes a stream of `Result`, as a file of a [disk](../../storage/guide/storage.md),
an answer of the `HttpClient`, or the body of a request that was not read, so the file never
stays in memory:

```rust
# use athenna::prelude::*;
async fn invoice(ctx: Context) -> Result<Response> {
    let id: u64 = ctx.request.param("id")?;
    let file = Storage::disk("s3")?.get_stream(&format!("invoices/{id}.pdf")).await?;

    ctx.response.try_download_stream("invoice.pdf", file).await
}
```

### Errors and Clients That Leave

The status and the headers are decided before the closure runs, so an error in the middle
can no longer become the answer. The connection closes without the end of the body, so the
browser never takes it as a whole answer, and the error goes to the
[handler of errors](errors.md), as any other: it writes the log and reaches what reports
errors, and its answer is dropped. A panic in the closure goes the same way. The pieces that
had not left yet are lost, and an error that comes at once may close the connection before
the status; a `TestRequest` keeps every piece that was made.

When the browser leaves, the closure stops at its next `send()`, which fails with the code
`E_CLIENT_GONE`, and the `?` returns it. This is not an error, so it is never reported.
`sender.closed()` waits until the browser leaves, for a closure that has nothing to send:

```rust
# use athenna::prelude::*;
async fn presence(ctx: Context) -> Result<Response> {
    ctx.response
        .event_stream(async |sender| {
            sender.send("online").await?;
            sender.closed().await; // until the page is closed

            Ok(())
        })
        .await
}
```

Up to 16 pieces wait for a slow client, then `send()` waits, so a fast closure never fills
the memory. The [terminators](middleware.md) and the log of the request run after the body
ends, or after the client leaves.

## Cookies

`ctx.response.cookie()` sends a cookie, and `without_cookie()` deletes one. The
[Cookies](cookies.md#sending-cookies) page shows their attributes.

## Reading the Response

A [middleware](middleware.md) after `ctx.next()`, an interceptor and a terminator may read
what the answer has:

| Method | Description |
| --- | --- |
| `sent()` | Tells if the answer was given. |
| `status_code()` | The status, 200 unless `status()` changed it. |
| `body()` | The value given to `send()`, as JSON. `null` before it, and for a file. |
| `headers()` | The headers, as a JSON object with the names in lower case. |
| `response_time()` | How long the request has taken. In a terminator, until its body was sent. |
