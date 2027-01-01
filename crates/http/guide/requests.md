# HTTP Requests

> **TL;DR** `ctx.request` has all that the client sent: parameters, query, headers,
> cookies, body and files. Describe the input with `#[derive(RouteSchema)]` and your
> method receives it already validated and typed.

- [Introduction](#introduction)
- [Interacting With the Request](#interacting-with-the-request)
    - [Request Path, Host and Method](#request-path-host-and-method)
    - [The IP Address of the Client](#the-ip-address-of-the-client)
    - [Content Negotiation](#content-negotiation)
- [Route Parameters](#route-parameters)
- [Retrieving Input](#retrieving-input)
    - [The Query String](#the-query-string)
    - [The Body](#the-body)
    - [Nested Fields](#nested-fields)
    - [The Raw Body](#the-raw-body)
- [Headers](#headers)
- [Cookies](#cookies)
- [Typed Requests](#typed-requests)
    - [Validation Errors](#validation-errors)
    - [Reading Validated Input](#reading-validated-input)
- [Files](#files)
    - [Retrieving Uploaded Files](#retrieving-uploaded-files)
    - [Validating Files](#validating-files)
    - [Storing Uploaded Files](#storing-uploaded-files)
    - [Upload Limits](#upload-limits)
- [Streaming the Body](#streaming-the-body)
- [Query Filters](#query-filters)
    - [Restricting What the Client May Send](#restricting-what-the-client-may-send)
    - [Reading Filters Without a Request](#reading-filters-without-a-request)
- [Old Input](#old-input)

## Introduction

`ctx.request` has everything that the client sent: the URL, the parameters of the route, the
query, the headers, the cookies, the body and the files of a form. Every method, middleware
and handler of errors receives it in its context:

```rust
use athenna::prelude::*;

async fn show(ctx: Context) -> Result<Response> {
    let id: u64 = ctx.request.param("id")?;
    let page: u32 = ctx.request.query("page")?.unwrap_or(1);

    ctx.response.send(json!({ "id": id, "page": page }))
}

Route::get("/orders/:id", show);
```

Athenna reads the body before the middlewares, so your method finds it ready. When you
describe a route with a [`RouteSchema`](#typed-requests), the request also gives each part
already typed and validated.

## Interacting With the Request

### Request Path, Host and Method

The request knows where it was sent:

| Method | Example |
| --- | --- |
| `method()` | `GET` |
| `base_url()` | `/orders/7`, the path without the query |
| `original_url()` | `/orders/7?tab=items`, the path with the query |
| `route_url()` | `/orders/:id`, the path of the route |
| `route_name()` | `Some("orders.show")`, the name given by `.name()` |
| `base_host_url()` | `https://example.com/orders/7` |
| `original_host_url()` | `https://example.com/orders/7?tab=items` |
| `route_host_url()` | `https://example.com/orders/:id` |
| `protocol()` | `http` or `https` |
| `hostname()` | `example.com`, without the port |
| `port()` | `8080`: the one of the `Host` header, or else the one of the server |
| `version()` | `1.1` or `2.0`, the version of HTTP |
| `id()` | The id of the request, which the answer also sends in `X-Request-Id` |

You may see them at work in a test:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Config::set("app.url", "https://example.com")?;
Route::get("/orders/:id", async |ctx: Context| {
    let request = &ctx.request;

    ctx.response.send(json!({
        "method": request.method(),
        "path": request.base_url(),
        "url": request.original_url(),
        "route": request.route_url(),
        "name": request.route_name(),
        "host": request.hostname(),
    }))
})
.name("orders.show");

TestRequest::new()
    .get("/orders/7?tab=items")
    .header("Host", "example.com")
    .await
    .assert_body_deep_equal(json!({
        "method": "GET",
        "path": "/orders/7",
        "url": "/orders/7?tab=items",
        "route": "/orders/:id",
        "name": "orders.show",
        "host": "example.com",
    }));
# Ok(())
# }
```

`has_valid_signature()` tells if the URL is a signed one that nobody changed: see
[Signed URLs](urls.md#validating-signed-route-requests).

### The IP Address of the Client

`ip()` gives the address of who made the request, as `203.0.113.7`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/ip", async |ctx: Context| ctx.response.send(json!({ "ip": ctx.request.ip() })));

TestRequest::new()
    .get("/ip")
    .remote_address("203.0.113.7")
    .await
    .assert_body_deep_equal(json!({ "ip": "203.0.113.7" }));
# }
```

It is the address of the connection. When your application runs behind a load balancer or a
proxy, every connection comes from the proxy: list it in `http.trusted_proxies`, and `ip()`
is the address of the client that the proxy wrote in `X-Forwarded-For`, as `protocol()` and
`hostname()` follow its `X-Forwarded-Proto` and `X-Forwarded-Host`. The `X-Forwarded-*`
headers of any other request are removed, so a client never chooses its own address. The
[HTTP Server](server.md) page shows how to trust your proxies.

### Content Negotiation

`expects_json()` tells if the client asks for JSON, as an API or a script, and not for a
page: its `Accept` has a JSON type, as `application/json` or `application/vnd.api+json`, or
it sends `X-Requested-With: XMLHttpRequest` and accepts any type:

```rust
# use athenna::prelude::*;
async fn show(ctx: Context) -> Result<Response> {
    if ctx.request.expects_json() {
        return ctx.response.send(json!({ "name": "Ana" }));
    }

    ctx.response.html("<h1>Ana</h1>")
}
```

Athenna asks it too when a form fails its validation, to choose between sending the user
back to the page and answering the errors in JSON: see
[Validation Errors and Old Input](session.md#validation-errors-and-old-input).

## Route Parameters

You may read a parameter of the path with `param()`, as the type that you need. A value of
another type, as `/orders/abc` for a number, answers 404, as no order has such an id. In a
route with `*`, as `/files/*`, the name `*` reads the rest of the path:

```rust
# use athenna::prelude::*;
async fn show(ctx: Context) -> Result<Response> {
    let id: u64 = ctx.request.param("id")?;

    ctx.response.send(json!({ "id": id }))
}

async fn download(ctx: Context) -> Result<Response> {
    let path: String = ctx.request.param("*")?; // `docs/intro.pdf` of `/files/docs/intro.pdf`

    ctx.response.send(json!({ "path": path }))
}
```

A name that the route does not have is a mistake of the code, so it answers 500.
`params()` gives every parameter as a JSON object of texts, as `{ "id": "7" }`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders/:id", async |ctx: Context| {
    let id: u64 = ctx.request.param("id")?;

    ctx.response.send(json!({ "id": id, "params": ctx.request.params() }))
});

let request = TestRequest::new();

request
    .get("/orders/7")
    .await
    .assert_body_deep_equal(json!({ "id": 7, "params": { "id": "7" } }));
request.get("/orders/abc").await.assert_status_code(404);
# }
```

## Retrieving Input

### The Query String

`query()` reads a value of the query, as a text, a number or a boolean, and `None` when it is
missing. A value of another type, as `?page=abc` for a number, answers 422. When a name
repeats, as `?tag=a&tag=b`, it reads the first value, and `queries()` gives the whole query
as a JSON object, with a list for a name that repeats:

```rust
# use athenna::prelude::*;
async fn index(ctx: Context) -> Result<Response> {
    let page: u32 = ctx.request.query("page")?.unwrap_or(1);
    let search: Option<String> = ctx.request.query("search")?;
    let tags = ctx.request.queries()["tag"].clone(); // `["a", "b"]` for `?tag=a&tag=b`

    ctx.response.send(json!({ "page": page, "search": search, "tags": tags }))
}
```

### The Body

`body()` gives the body as JSON, read by its `Content-Type`:

| `Content-Type` | `body()` |
| --- | --- |
| `application/json`, or any type that ends with `+json` | The JSON, as it was sent. A JSON that cannot be read answers 400. |
| `application/x-www-form-urlencoded` | A JSON object of texts, as a form of a page sends it. |
| `multipart/form-data` | A JSON object: each field a text, and each file an entry that stands for it. The files are read with [`file()`](#files). |
| `text/plain`, or any `text/` type | A JSON text. |

An empty body is `{}`. Any other type answers 415, unless the route
[streams its body](#streaming-the-body).

You may read one field with `input()`, as the type that you need, with dots for a field
inside another, as `address.city`. It is `None` when the field is missing, and a value of
another type answers 422. `payload()` is the same as `input()`:

```rust
# use athenna::prelude::*;
async fn store(ctx: Context) -> Result<Response> {
    let name: String = ctx.request.input("name")?.unwrap_or_default();
    let city: Option<String> = ctx.request.input("address.city")?;
    let tags: Vec<String> = ctx.request.input("tags")?.unwrap_or_default();

    ctx.response.status(201).send(json!({ "name": name, "city": city, "tags": tags }))
}
```

`only()` keeps the fields of the body with these names, and `except()` every other one, as a
JSON object:

```rust
# use athenna::prelude::*;
async fn update(ctx: Context) -> Result<Response> {
    let changes = ctx.request.only(["name", "email"]); // `role` stays out

    ctx.response.send(changes)
}
```

The texts of a form arrive as they were sent: no field is trimmed, and an empty one stays
`""`. A rule as `trim` of a [typed request](#typed-requests) changes them.

The body is read up to `http.body_limit`, 1 MB, and `.body_limit()` changes it for a route.
A bigger body answers 413 before the middlewares, and one that arrives too slowly answers
408:

```rust
# use athenna::prelude::*;
Route::post("/imports", async |ctx: Context| ctx.response.status(202).send(()))
    .body_limit(10.megabytes());
```

### Nested Fields

The names with brackets nest, in the query and in every form: `address[city]` is the field
`city` of `address`, `items[0][sku]` the `sku` of the first item of `items`, and `tags[]` adds
to the list `tags`. A name that repeats is a list too. Indexes make a list in their order,
also with gaps, so a form that removed its first row, and sends `items[1]` and `items[2]`,
still gives a list of two:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::post("/orders", async |ctx: Context| ctx.response.send(ctx.request.body()));

TestRequest::new()
    .post("/orders")
    .header("Content-Type", "application/x-www-form-urlencoded")
    .payload("name=Ana+Lima&address[city]=Lima&tags[]=new&tags[]=paid")
    .await
    .assert_body_deep_equal(json!({
        "name": "Ana Lima",
        "address": { "city": "Lima" },
        "tags": ["new", "paid"],
    }));
# }
```

`query()` and `input()` read a nested field with dots or with brackets, as `filter.status`
or `filter[status]`.

### The Raw Body

`raw_body()` gives the bytes of the body as they arrived, before they became JSON, as to check
the signature of a webhook. The body is read before the middlewares, so a middleware may
check it too:

```rust
# use athenna::prelude::*;
# fn verify(payload: &[u8], signature: &str) -> bool { !payload.is_empty() && !signature.is_empty() }
async fn webhook(ctx: Context) -> Result<Response> {
    let signature = ctx.request.header("X-Signature").unwrap_or_default();

    if !verify(ctx.request.raw_body(), signature) {
        return Err(ForbiddenException::new("The signature is not valid."));
    }

    ctx.response.send(())
}
```

It is empty for a form with files, whose files never stay in memory, and on a route that
[streams its body](#streaming-the-body).

## Headers

`header()` reads a header, without a difference of case in its name, and `headers()` gives all
of them as a JSON object, with the names in lower case and the values of a name that repeats
joined by `, `:

```rust
# use athenna::prelude::*;
async fn show(ctx: Context) -> Result<Response> {
    let agent = ctx.request.header("User-Agent").unwrap_or("unknown");
    let language = ctx.request.headers()["accept-language"].clone();

    ctx.response.send(json!({ "agent": agent, "language": language }))
}
```

## Cookies

You may read a cookie with `ctx.request.cookie(name)`, already decrypted, and every cookie
with `cookies()`. The [Cookies](cookies.md#reading-cookies) page tells how Athenna encrypts
them.

## Typed Requests

Most routes expect some input: an id in the path, a page in the query, a JSON body. You may
describe it with `#[derive(RouteSchema)]`, on a struct whose fields are `params`, `query`,
`body` and `headers`, each one a type with `#[derive(Validate)]`. A part that you leave out
stays JSON. Your method takes `Context<T>`, and reads each part already typed:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct OrderParams {
    pub id: u64,
}

#[derive(Debug, Validate)]
pub struct NewItem {
    #[validate(min_length(2))]
    pub name: String,
    pub quantity: u32,
}

#[derive(RouteSchema)]
pub struct AddItem {
    params: OrderParams,
    body: NewItem,
}

async fn add_item(ctx: Context<AddItem>) -> Result<Response> {
    let id = ctx.request.params().id;
    let item = ctx.request.body();

    ctx.response
        .status(201)
        .send(json!({ "order": id, "name": item.name, "quantity": item.quantity }))
}

Route::post("/orders/:id/items", add_item);
```

| Method | Gives |
| --- | --- |
| `ctx.request.params()` | The type of `params` |
| `ctx.request.queries()` | The type of `query` |
| `ctx.request.body()` | The type of `body` |
| `ctx.request.headers()` | The type of `headers` |

The [rules](../../validator/guide/validation.md) of each type run on its part. The path, the
query and the headers carry texts, so `"7"` is read as `7` for a `u64`. A header is read by
its name in lower case, so give its field that name:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct Signed {
    #[serde(rename = "x-signature")]
    pub signature: String,
}
```

The parts are validated after the middlewares and before your method, so a middleware sees
the request as it came, and takes `Context`. The same types describe the route in the
[OpenAPI document](openapi.md), and `#[response(..)]` the types of its
[answers](responses.md#response-types).

### Validation Errors

When a part fails, your method does not run: the request answers a 422 with the problems of
every part at once, at most 100, in the order body, headers, params and query. Each problem
says its part in `in`:

```rust standalone_crate
# use athenna::prelude::*;
# #[derive(Debug, Validate)]
# pub struct OrderParams {
#     pub id: u64,
# }
# #[derive(Debug, Validate)]
# pub struct NewItem {
#     #[validate(min_length(2))]
#     pub name: String,
#     pub quantity: u32,
# }
# #[derive(RouteSchema)]
# pub struct AddItem {
#     params: OrderParams,
#     body: NewItem,
# }
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::post("/orders/:id/items", async |ctx: Context<AddItem>| ctx.response.send(()));

let response = TestRequest::new()
    .post("/orders/abc/items")
    .body(json!({ "name": "P", "quantity": 1 }))
    .await;

response
    .assert_status_code(422)
    .assert_body_contains(json!({ "code": "E_VALIDATION_ERROR" }));

let details = response.json()["details"].clone();

assert_eq!(details[0]["in"], "body");
assert_eq!(details[0]["field"], "name");
assert_eq!(details[1]["in"], "params");
assert_eq!(details[1]["field"], "id");
# }
```

The [Validation](../../validator/guide/validation.md#validation-errors) page shows the whole
answer. On a route with a [session](session.md), a form of a page that fails goes back to
its page instead, with its errors and what the user typed: see
[Validation Errors and Old Input](session.md#validation-errors-and-old-input). A rule that
cannot run, as one whose database is down, fails the request with its own error.

### Reading Validated Input

Once a part is validated, the other methods of the request read the validated one too:
`input()`, `only()`, `except()`, `param()`, `query()`, `header()` and
[`filters()`](#query-filters) see the values after their rules, as `trim`. The body and the
query keep only the fields of their types, so a field that the type does not have, as
`role`, never reaches your method. The parameters and the headers keep the others too:

```rust standalone_crate
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct UpdateUser {
    #[validate(trim, min_length(2))]
    pub name: String,
}

#[derive(RouteSchema)]
pub struct EditUser {
    body: UpdateUser,
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::patch("/users/:id", async |ctx: Context<EditUser>| {
    ctx.response.send(ctx.request.only(["name", "role"]))
});

TestRequest::new()
    .patch("/users/7")
    .body(json!({ "name": "  Ana  ", "role": "admin" }))
    .await
    .assert_body_deep_equal(json!({ "name": "Ana" }));
# }
```

## Files

### Retrieving Uploaded Files

A form with files, `multipart/form-data`, gives its fields to `body()` as texts, with an
entry in the place of each file, and each file goes to a temporary file of its own, never to
memory. The temporary files are deleted at the end of the request, also when the client goes
away in the middle.

`file()` gives the first file of a field, as an `UploadedFile`, and `None` when the user chose
none:

```rust
# use athenna::prelude::*;
async fn update(ctx: Context) -> Result<Response> {
    let Some(avatar) = ctx.request.file("avatar") else {
        return Err(UnprocessableEntityException::new("Send an avatar."));
    };

    ctx.response.send(json!({ "name": avatar.client_name(), "size": avatar.size() }))
}
```

`files()` gives every file of a field, in the order the user chose them, as for an input
named `photos[]`, and `all_files()` every file of the form, in the order they arrived. A
field inside another, as `docs[resume]`, is read as `docs.resume` or `docs[resume]`.
`is_multipart()` tells if the body is such a form.

| Method of `UploadedFile` | Description |
| --- | --- |
| `client_name()` | The name of the file in the computer of the user, as `Ana's photo.PNG`, without its folders. |
| `client_extension()` | The extension of that name, as `PNG`. |
| `client_content_type()` | The `Content-Type` that the browser sent with the file. |
| `content_type()` | The type, from the first bytes of the file, as `image/png`. `None` for a text, as CSV, whose bytes tell nothing. |
| `extension()` | The extension of that type, as `png`. |
| `size()` | The size, in bytes. |
| `field()` | The field of the form, with dots, as `docs.resume`. |
| `path()` | Where the temporary file is, for a library that reads it by itself. |
| `bytes().await` | Every byte of the file, in memory. |

The user chooses the name and the `Content-Type`, so never use them as a path or to tell what
the file is: `content_type()` and `extension()` come from the bytes. Here a PNG named
`ana.gif` is still a PNG:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::post("/avatars", async |ctx: Context| {
    let Some(avatar) = ctx.request.file("avatar") else {
        return Err(UnprocessableEntityException::new("Send an avatar."));
    };

    ctx.response.send(json!({
        "name": ctx.request.input::<String>("name")?,
        "file": avatar.client_name(),
        "type": avatar.content_type(),
        "size": avatar.size(),
    }))
});

let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];

TestRequest::new()
    .post("/avatars")
    .field("name", "Ana Lima")
    .file("avatar", "ana.gif", png.to_vec())
    .await
    .assert_body_deep_equal(json!({
        "name": "Ana Lima",
        "file": "ana.gif",
        "type": "image/png",
        "size": 12,
    }));
# }
```

### Validating Files

A field of a [typed body](#typed-requests) may be an `UploadedFile`, an
`Option<UploadedFile>` for a file that the user may leave out, or a `Vec<UploadedFile>` for an
input named `photos[]`. A file is only a file of its own request: a JSON that looks like one
is not:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct UpdateProfile {
    #[validate(min_length(2))]
    pub name: String,
    #[validate(image, max_kilobytes(2048))]
    pub avatar: UploadedFile,
    #[validate(image)]
    pub photos: Option<Vec<UploadedFile>>,
}

#[derive(RouteSchema)]
pub struct Profile {
    body: UpdateProfile,
}

async fn update(ctx: Context<Profile>) -> Result<Response> {
    let avatar = &ctx.request.body().avatar;

    ctx.response.send(json!({ "avatar": avatar.client_name() }))
}
```

The rules `file`, `image`, `mimes`, `extensions`, `min_kilobytes` and `max_kilobytes` are on
the [Validation](../../validator/guide/validation.md#files) page.

### Storing Uploaded Files

With the `storage` feature, `store()` keeps a file on a
[disk](../../storage/guide/storage.md), in a folder, with a random name and the extension of
its type, as `avatars/9f1c….png`. It returns a `StoreFile`: `.disk()` chooses the disk, the
default one without it, and `.await` gives the path of the file on the disk:

```rust
# use athenna::prelude::*;
async fn update(ctx: Context) -> Result<Response> {
    let Some(avatar) = ctx.request.file("avatar") else {
        return Err(UnprocessableEntityException::new("Send an avatar."));
    };
    let path = avatar.store("avatars").disk("s3").await?;

    ctx.response.send(json!({ "path": path }))
}
```

`store_as(folder, name)` chooses the name. Never give it `client_name()`: the user chooses
it, and it could take the place of the file of another user.

A text, whose bytes tell no type, takes the extension of its name only when it is `csv`,
`tsv`, `txt` or `json`. A page, as HTML or XML, is kept with no extension and the type
`application/octet-stream`, also by `store_as()`, so its script never runs from a public disk.
In your tests, a fake disk keeps the files in memory:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
Config::set("storage.disks.avatars", DiskConfig::fake())?;

Route::post("/avatars", async |ctx: Context| {
    let Some(avatar) = ctx.request.file("avatar") else {
        return Err(UnprocessableEntityException::new("Send an avatar."));
    };
    let path = avatar.store("avatars").disk("avatars").await?;

    ctx.response.status(201).send(json!({ "path": path }))
});

# let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
let response = TestRequest::new()
    .post("/avatars")
    .file("avatar", "ana.gif", png.to_vec())
    .await;
let path = response.assert_status_code(201).json()["path"].as_str().unwrap_or_default().to_string();

assert!(path.starts_with("avatars/") && path.ends_with(".png"));
assert!(Storage::disk("avatars")?.exists(&path).await?);
# Ok(())
# }
```

### Upload Limits

The forms with files read `http.uploads`. Past a limit, the request answers 413 before the
middlewares:

| Key | Default | Description |
| --- | --- | --- |
| `http.uploads.limit` | 16 MB | The biggest form, with its files. `.upload_limit()` changes it for a route. |
| `http.uploads.max_files` | `20` | The most files of a form. |
| `http.uploads.max_fields` | `1000` | The most fields of a form, besides its files. |
| `http.uploads.dir` | The temporary folder of the system | Where the temporary files go. |
| `http.uploads.enabled` | `true` | Off, a form with files answers 415. |

The texts of the fields, with their names and the names of the files, fit in the
`body_limit` of the route. A route that receives big files raises its own limit:

```rust
# use athenna::prelude::*;
Route::post("/videos", async |ctx: Context| ctx.response.status(201).send(()))
    .upload_limit(500.megabytes());
```

## Streaming the Body

A route that receives a big body, as a video or a backup, may read it in pieces, as they
arrive, without keeping it in memory. Give the route `.stream_body()`, and take the body once
in your method with `ctx.request.stream()`, a `BodyStream`. Its body is not read before the
middlewares, so it may have any `Content-Type`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::put("/backups", async |ctx: Context| {
    let mut body = ctx.request.stream()?;
    let mut size = 0;

    while let Some(chunk) = body.chunk().await? {
        size += chunk.len();
    }

    ctx.response.send(json!({ "size": size }))
})
.stream_body()
.upload_limit(2.gigabytes())
.timeout(None);

TestRequest::new()
    .put("/backups")
    .header("Content-Type", "application/octet-stream")
    .payload(vec![0_u8; 3 * 1024 * 1024])
    .await
    .assert_body_deep_equal(json!({ "size": 3 * 1024 * 1024 }));
# }
```

A `BodyStream` is also an `AsyncRead`, so it goes straight to a disk of storage with
[`put_stream()`](../../storage/guide/storage.md#streaming-large-files):

```rust
# use athenna::prelude::*;
Route::put("/backups/:id", async |ctx: Context| {
    let id: u64 = ctx.request.param("id")?;

    Storage::disk("s3")?
        .put_stream(&format!("backups/{id}.tar"), ctx.request.stream()?)
        .await?;

    ctx.response.status(201).send(())
})
.stream_body()
.upload_limit(2.gigabytes())
.timeout(None);
```

- The limit of the body is the one of the forms with files, `.upload_limit()` or
  `http.uploads.limit`. A bigger body stops with a 413, and one that arrives too slowly with
  a 408, which the answer shows even when your code returned another error, as the one of
  the storage.
- Your method reads the body, so the time of `http.timeout`, 30 seconds, counts it: give a
  big body `.timeout(None)`.
- `body()` is `{}` and `raw_body()` is empty. `stream()` answers 500 on a route without
  `.stream_body()`, and when the body was already taken.
- A body that your method did not take goes away when the method returns.

## Query Filters

A list, as `GET /users`, often lets the client choose the page, the fields, the conditions
and the order. `ctx.request.filters()` reads them from the query, as
[`FilterOptions`](../../common/guide/pagination.md#filter-options):

| Parameter | Example | Field |
| --- | --- | --- |
| `page` | `?page=2` | `page`, from 0 |
| `limit` | `?limit=20` | `limit`, 10 without it |
| `search` | `?search=ana` | `search` |
| `select` | `?select=id,name` | `select` |
| `includes` | `?includes=profile` | `includes` |
| `where` | `?where=status:=:active,age:>=:18` | `wheres` |
| `order_by` | `?order_by=-created_at,name` | `order_by`, with `-` for `DESC` |

Each condition of `where` is `field:op:value`, with commas between them, where `op` is one of
`=`, `!=`, `>`, `>=`, `<`, `<=`, `in`, `not_in`, `contains`, `not_contains`, `between` and
`not_between`. A value is `null`, a number, a boolean, JSON as `[1,2]`, a list as `a__b`, or
a text, and quotes keep a comma inside a text, as `name:contains:"Lima, Ana"`. The query
builder reads the page of a list from them, in
[Database: Pagination](../../database/guide/pagination.md#pages-from-a-request).

### Restricting What the Client May Send

`filters()` returns a `RequestFiltersOptions`, whose methods say what the client may send,
and `.await` reads the filters:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/users", async |ctx: Context| {
    let filters = ctx
        .request
        .filters()
        .select(["id", "name"])
        .wheres(["status", "age"])
        .order_by(["created_at"])
        .max_limit(50)
        .await?;

    ctx.response.send(json!({
        "page": filters.page,
        "limit": filters.limit,
        "where": filters.wheres,
        "order_by": filters.order_by,
    }))
});

let request = TestRequest::new();

request
    .get("/users")
    .query("page", "2")
    .query("limit", "500")
    .query("where", "status:=:active,age:>=:18")
    .query("order_by", "-created_at")
    .await
    .assert_body_deep_equal(json!({
        "page": 2,
        "limit": 50,
        "where": [
            { "field": "status", "op": "=", "value": "active" },
            { "field": "age", "op": ">=", "value": 18 },
        ],
        "order_by": [{ "field": "created_at", "direction": "DESC" }],
    }));
request
    .get("/users")
    .query("where", "password:=:x")
    .await
    .assert_status_code(422)
    .assert_body_contains(json!({ "code": "E_INVALID_FILTER" }));
# }
```

| Method | Description |
| --- | --- |
| `select(columns)` | The fields that `select` may ask. |
| `includes(relations)` | The relations that `includes` may load. |
| `wheres(fields)` | The fields that `where` may filter, as `status` or `profile.bio`. |
| `order_by(fields)` | The fields that `order_by` may sort. |
| `search(false)` | Drop the `search` of the client. |
| `max_limit(n)` | The largest `limit`: a larger one becomes it. |
| `defaults(options)` | The values of the parameters that the client does not send, as a `FilterOptions`. |
| `on_denied(OnDenied::Ignore)` | Drop what is not allowed, instead of the 422. |
| `sync()` | Read the filters without `.await`. |

Without a list, everything is allowed. Something out of a list, or a condition that cannot be
read, answers a 422 `E_INVALID_FILTER`, which says the parameter and the value, unless
`.on_denied(OnDenied::Ignore)` drops it:

```rust
# use athenna::prelude::*;
async fn index(ctx: Context) -> Result<Response> {
    let filters = ctx
        .request
        .filters()
        .select(["id", "name"])
        .on_denied(OnDenied::Ignore)
        .await?; // `?select=id,password` gives `["id"]`

    ctx.response.send(json!({ "select": filters.select }))
}
```

### Reading Filters Without a Request

`FiltersParser::parse()` reads the filters of a query that you already have as JSON, as one
that a job received, with the same methods:

```rust
# use athenna::prelude::*;
let filters = FiltersParser::parse(json!({ "page": "2", "order_by": "-created_at" })).sync()?;

assert_eq!(filters.page, 2);
assert_eq!(filters.order_by[0].direction, Direction::Desc);
# Ok::<(), Exception>(())
```

`FiltersParser::split_where_tokens()` splits a text of `where` at its commas, and
`FiltersParser::parse_value()` reads one value, as `where` does.

## Old Input

When a form of a page fails its validation on a route with a session, the user goes back to
it, and `ctx.request.old()` reads what the user typed, to fill the form again, with dots for
a field inside another. A password never comes back, nor a file. It returns a `Result`, as
the methods of the session: on a route without one, it answers 500:

```rust
# use athenna::prelude::*;
async fn create(ctx: Context) -> Result<Response> {
    let city: String = ctx.request.old("address.city")?.unwrap_or_default();

    ctx.response.send(json!({ "city": city }))
}
```

The [Validation Errors and Old Input](session.md#validation-errors-and-old-input) page shows
how a view reads them.
