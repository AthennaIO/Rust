# Routing

> **TL;DR** Write your routes in one file with `Route::get("/orders/:id", ...)`, and use
> `Route::group()` to share a prefix and middleware among many of them.
> `ctx.request.param()` reads a parameter with its type, and the wrong type answers 404.

- [Introduction](#introduction)
- [Basic Routing](#basic-routing)
    - [Available Router Methods](#available-router-methods)
    - [Closures and Controllers](#closures-and-controllers)
    - [Redirect Routes](#redirect-routes)
    - [View Routes](#view-routes)
- [Route Parameters](#route-parameters)
    - [The Rest of the Path](#the-rest-of-the-path)
    - [How a Route Is Found](#how-a-route-is-found)
- [Named Routes](#named-routes)
- [Route Groups](#route-groups)
    - [Prefixes](#prefixes)
    - [Middleware](#middleware)
    - [Route Names in Groups](#route-names-in-groups)
    - [Other Options of a Group](#other-options-of-a-group)
- [Resource Routes](#resource-routes)
- [Fallback Routes](#fallback-routes)
- [Route Data](#route-data)
- [Route Options](#route-options)
- [Registering the Routes](#registering-the-routes)
- [Listing Your Routes](#listing-your-routes)
    - [The `route:list` Command](#the-routelist-command)

## Introduction

A route tells Athenna what answers a request: a method, as `GET`, a path, as `/orders/:id`,
and the code that runs. The most basic route takes a path and a closure:

```rust
use athenna::prelude::*;

Route::get("/greeting", async |ctx: Context| ctx.response.send("Hello World"));
```

Your routes live together in one file of your application, with their groups, prefixes and
middlewares, so one place shows what protects each route. A group covers many controllers
at once, and a controller never says its own path.

## Basic Routing

### Available Router Methods

`Route` has a function for each method of HTTP:

| Function | Answers |
| --- | --- |
| `Route::get(path, handler)` | `GET` and `HEAD` |
| `Route::post(path, handler)` | `POST` |
| `Route::put(path, handler)` | `PUT` |
| `Route::patch(path, handler)` | `PATCH` |
| `Route::delete(path, handler)` | `DELETE` |
| `Route::options(path, handler)` | `OPTIONS` |
| `Route::head(path, handler)` | `HEAD` |
| `Route::any(path, handler)` | `GET`, `HEAD`, `POST`, `PUT`, `PATCH`, `DELETE` and `OPTIONS` |
| `Route::route(path, methods, handler)` | The methods of the list |

You may answer a few methods at one path with `Route::route()`:

```rust
# use athenna::prelude::*;
Route::route("/search", [Method::GET, Method::POST], async |ctx: Context| {
    ctx.response.send(json!([]))
});
```

A `GET` route answers `HEAD` too, with the same status and headers and without the body. A
request to a path that no route has answers 404, and so does a method that the path does
not have:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders", async |ctx: Context| ctx.response.send(json!([1, 2])));

let request = TestRequest::new();
let response = request.head("/orders").await;

response
    .assert_status_code(200)
    .assert_header_contains(json!({ "content-length": "5" }));
assert_eq!(response.text(), "");

request.delete("/orders").await.assert_status_code(404);
# }
```

### Closures and Controllers

A route is answered by a closure, a function or a method of a
[controller](controllers.md). Each one receives the context of the request, `ctx: Context`,
and returns `Result<Response>`, which `ctx.response.send()` gives:

```rust
# use athenna::prelude::*;
#[controller]
pub struct OrderController;

impl OrderController {
    pub async fn show(&self, ctx: Context) -> Result<Response> {
        let id: u64 = ctx.request.param("id")?;

        ctx.response.send(json!({ "id": id }))
    }
}

async fn health(ctx: Context) -> Result<Response> {
    ctx.response.send("ok")
}

Route::get("/orders/:id", OrderController::show);
Route::get("/health", health);
Route::get("/ping", async |ctx: Context| ctx.response.send("pong"));
```

A route points to the method itself, as `OrderController::show`, so the compiler checks
that the controller and its method exist.

### Redirect Routes

A route that only sends the browser to another URL may use `Route::redirect()`, with the
status of the redirect, as 301 or 302:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::redirect("/home", "/dashboard", 302);
Route::redirect("/blog", "https://blog.example.com", 301);

TestRequest::new()
    .get("/home")
    .await
    .assert_status_code(302)
    .assert_header_contains(json!({ "location": "/dashboard" }));
# }
```

A redirect route answers `GET` and `HEAD`.

### View Routes

A route that only shows a template may use `Route::view()`, with the name of the view and
its data, as `Route::view("/welcome", "welcome", json!({ "name": "Ana" }))`. It answers
`GET` and `HEAD` with a template of `resources/views`, and needs the `view` feature. See
[Views](../../view/guide/views.md) to write the template.

## Route Parameters

A part of the path may be a parameter: a `:` and a name of letters, numbers and `_`, as
`:id` or `:order_id`. You may read it with `ctx.request.param()`, as the type that you
need:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/users/:user/orders/:id", async |ctx: Context| {
    let user: String = ctx.request.param("user")?;
    let id: u64 = ctx.request.param("id")?;

    ctx.response.send(json!({ "user": user, "id": id }))
});

let request = TestRequest::new();

request
    .get("/users/ana/orders/7")
    .await
    .assert_body_deep_equal(json!({ "user": "ana", "id": 7 }));
request.get("/users/ana/orders/abc").await.assert_status_code(404);
# }
```

A value that is not of the type, as `abc` for a `u64`, answers 404, as no order has it.
Reading a name that the route does not have is a mistake of your code, and answers 500.
`ctx.request.params()` gives every parameter at once, as a JSON object of texts, and a
[typed request](requests.md) reads them already validated, as a struct.

A parameter is a whole part of the path, between two `/`: `/reports/:year-:month` is a
[mistake of the routes](#registering-the-routes).

### The Rest of the Path

A `*` at the end of a path takes the rest of it, `/` included. You may read it as the
parameter `*`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/files/*", async |ctx: Context| {
    let path: String = ctx.request.param("*")?;

    ctx.response.send(json!({ "path": path }))
});

let request = TestRequest::new();

request
    .get("/files/invoices/2026/7.pdf")
    .await
    .assert_body_deep_equal(json!({ "path": "invoices/2026/7.pdf" }));
request.get("/files").await.assert_status_code(404);
# }
```

`/files/*` needs the `/` after `files`, so `/files` alone is not one of its paths. A route
of `/*` answers `/` too.

### How a Route Is Found

You may write a path with or without its first and last `/`: `orders/` is `/orders`. To
find the route of a request, Athenna reads its path part by part:

- A fixed part wins over a parameter, and a parameter over `*`, so `/users/new` and
  `/users/:id` live together. When a way ends without a route, the search goes back and
  tries the next one.
- The path of the request must match as it is: `/users/` does not reach `/users`, and
  `/Users` does not reach `/users`.
- Each part is decoded alone, so a `%2F` stays inside its parameter, as `a/b`.
- A part with a broken escape, as `%zz`, answers 400, and a parameter longer than
  `http.max_param_length` characters (100) answers 414.

You may see each of these in a test:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/users/new", async |ctx: Context| ctx.response.send("form"));
Route::get("/users/:id", async |ctx: Context| {
    let id: String = ctx.request.param("id")?;

    ctx.response.send(json!({ "id": id }))
});

let request = TestRequest::new();

assert_eq!(request.get("/users/new").await.text(), "form");
request
    .get("/users/a%2Fb")
    .await
    .assert_body_deep_equal(json!({ "id": "a/b" }));
request.get("/Users/new").await.assert_status_code(404);
request.get("/users/%zz").await.assert_status_code(400);
request
    .get(&format!("/users/{}", "a".repeat(101)))
    .await
    .assert_status_code(414);
# }
```

## Named Routes

You may give a route a name with `name()`. A method reads the name of its route with
`ctx.request.route_name()`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders/:id", async |ctx: Context| {
    ctx.response.send(json!({ "route": ctx.request.route_name() }))
})
.name("orders.show");

TestRequest::new()
    .get("/orders/7")
    .await
    .assert_body_deep_equal(json!({ "route": "orders.show" }));
# }
```

A name lets you build the URL of a route, so a link never breaks when its path changes.
See [URL Generation](urls.md#urls-for-named-routes).

## Route Groups

A group shares a prefix, middlewares, interceptors and terminators among many routes.
Create the routes inside the closure of `Route::group()`, and chain the options of the
group after it:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::group(|| {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])))
        .name("admin.orders");
})
.prefix("/admin")
.middleware(async |ctx: Context| {
    ctx.response.header("X-Area", "admin");

    Ok(())
});

TestRequest::new()
    .get("/admin/orders")
    .await
    .assert_status_code(200)
    .assert_header_contains(json!({ "x-area": "admin" }));
# }
```

### Prefixes

A group may have groups inside it. The prefixes join from the outside in, and a route may
have a prefix of its own, which comes last:

```rust standalone_crate
# use athenna::prelude::*;
Route::group(|| {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));

    Route::group(|| {
        Route::get("/report", async |ctx: Context| ctx.response.send(json!({})))
            .prefix("/monthly");
    })
    .prefix("/admin");
})
.prefix("/v1");

let urls: Vec<String> = Route::list().into_iter().map(|route| route.url).collect();

assert_eq!(urls, ["/v1/orders", "/v1/admin/monthly/report"]);
```

### Middleware

The middlewares of a group run before the method of each of its routes. The ones of an outer
group run first, then the ones of an inner group, then the ones of the route, each in the
order of its calls:

```rust standalone_crate
# use athenna::prelude::*;
async fn authenticate(_: Context) -> Result<()> {
    Ok(())
}

async fn audit(_: Context) -> Result<()> {
    Ok(())
}

async fn throttle(_: Context) -> Result<()> {
    Ok(())
}

Route::group(|| {
    Route::group(|| {
        Route::post("/orders", async |ctx: Context| ctx.response.send(json!({})))
            .middleware(throttle);
    })
    .middleware(audit);
})
.middleware(authenticate);

let route = &Route::list()[0];

assert_eq!(route.middlewares.middlewares, ["authenticate", "audit", "throttle"]);
```

`.interceptor()` and `.terminator()` of a group work the same way, and follow the same
order. The middlewares of the server, which run in every request, come before all of them.
See [Middleware](middleware.md) to write your own.

A group may also name a middleware, as the ones of Athenna that give its routes a
[session](session.md) and [CSRF protection](csrf.md):

```rust
# use athenna::prelude::*;
Route::group(|| {
    Route::post("/user/email", async |ctx: Context| ctx.response.send("Changed"));
})
.middleware("session")
.middleware("csrf");
```

### Route Names in Groups

A group has no name of its own, so each route takes its whole name, as `admin.orders` in
the example above.

### Other Options of a Group

A group may also change the limits and the documentation of each of its routes:

| Method | Description |
| --- | --- |
| `prefix(prefix)` | A prefix before the path of each route. |
| `middleware(m)`, `interceptor(i)`, `terminator(t)` | What runs around each route. See [Middleware](middleware.md). |
| `body_limit(bytes)`, `upload_limit(bytes)`, `timeout(time)` | The [limits](#route-options) of each route, unless the route or an inner group changed them. |
| `rate_limit(limit)` | How many requests each client may make. See [Rate Limiting](rate-limiting.md). |
| `helmet(helmet)` | The security headers. See [CORS and Security Headers](security-headers.md). |
| `tags(tags)`, `security(name)` | What the [OpenAPI document](openapi.md) says of each route. |

## Resource Routes

A controller with the methods of a resource, as `index`, `show` and `store`, may create all
of its routes at once with `Route::resource()`:

```rust
# use athenna::prelude::*;
# #[controller]
# pub struct OrderController;
# #[controller]
# impl OrderController {
#     pub async fn index(&self, ctx: Context) -> Result<Response> {
#         ctx.response.send(json!([]))
#     }
# }
Route::resource::<OrderController>("orders");
```

| Method | Path | Action |
| --- | --- | --- |
| `GET`, `HEAD` | `/orders` | `index` |
| `POST` | `/orders` | `store` |
| `GET`, `HEAD` | `/orders/:id` | `show` |
| `PUT` | `/orders/:id` | `update` |
| `DELETE` | `/orders/:id` | `delete` |

Only the methods that the controller has become routes. See
[Resource Controllers](controllers.md#resource-controllers) for the names of these routes,
nested resources and the options of a resource.

## Fallback Routes

An application that runs in the browser, with routes of its own, needs its page for every
path that the server does not know. `Route::fallback()` answers the `GET` and `HEAD`
requests that no route has, instead of a 404. Another method, as a `POST` to a missing
path, still answers 404.

In a group, a fallback answers only the paths under the prefix of the group, and runs its
middlewares. A prefix ends at a whole part, so `/admin` has `/admin/users`, but never
`/administrator`, and the fallback of the longest prefix wins:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::fallback(async |ctx: Context| ctx.response.html("<div id=\"app\"></div>"));

Route::group(|| {
    Route::fallback(async |ctx: Context| ctx.response.html("<div id=\"admin\"></div>"));
})
.prefix("/admin");

let request = TestRequest::new();

assert_eq!(request.get("/settings/profile").await.text(), "<div id=\"app\"></div>");
assert_eq!(request.get("/admin/users/7").await.text(), "<div id=\"admin\"></div>");
assert_eq!(request.get("/administrator").await.text(), "<div id=\"app\"></div>");
request.post("/settings").await.assert_status_code(404);
# }
```

A fallback comes last: a route, a file of the folder `public`, and a file of a
[mounted disk](../../storage/guide/storage.md#serving-files-over-http) answer before it.
Two fallbacks of the same prefix are a [mistake of the routes](#registering-the-routes).
The lists of routes show a fallback as `{fallback}` under its prefix, as
`/admin/{fallback}`, and the OpenAPI document leaves it out.

## Route Data

You may give a route a value with `data(key, value)`. Each request finds it in `ctx.data`
before the middlewares run, so one middleware of a group may check something that each route
says, as the permission that it needs:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
async fn authorize(ctx: Context) -> Result<()> {
    let permission = ctx.data.get::<String>("permission")?;
    let granted = ctx.request.header("x-permissions").unwrap_or_default();

    if !granted.split(',').any(|each| each == permission.as_str()) {
        return Err(ForbiddenException::new("You may not do this."));
    }

    Ok(())
}

Route::group(|| {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])))
        .data("permission", "orders:read".to_string());
    Route::delete("/orders/:id", async |ctx: Context| ctx.response.status(204).send(()))
        .data("permission", "orders:delete".to_string());
})
.middleware(authorize);

let request = TestRequest::new();

request
    .get("/orders")
    .header("X-Permissions", "orders:read")
    .await
    .assert_status_code(200);
request
    .delete("/orders/7")
    .header("X-Permissions", "orders:read")
    .await
    .assert_status_code(403);
# }
```

`ctx.data.get()` reads the value with the type it was given, so a text is a `String` both
times. A value of `data()` is the same in every request, and the log of each request writes
it with the rest of `ctx.data`.

## Route Options

Each route may change what it accepts, and what the documentation says of it:

```rust
# use athenna::prelude::*;
Route::post("/imports", async |ctx: Context| ctx.response.status(202).send(()))
    .name("imports.store")
    .body_limit(10.megabytes())
    .timeout(2.minutes())
    .tags(["imports"]);
```

| Method | Description |
| --- | --- |
| `name(name)` | The [name](#named-routes) of the route. |
| `prefix(prefix)` | A prefix before its path. |
| `middleware(m)`, `interceptor(i)`, `terminator(t)` | What runs around it. See [Middleware](middleware.md). |
| `data(key, value)` | A value for `ctx.data`. See [Route Data](#route-data). |
| `body_limit(bytes)` | The biggest body, instead of `http.body_limit` (1 MB). A bigger one answers 413. |
| `upload_limit(bytes)` | The biggest form with files, instead of `http.uploads.limit` (16 MB). |
| `timeout(time)` | How long the middlewares and the method may take, instead of `http.timeout` (30 seconds). A slower request answers 503, and `None` takes the limit away. |
| `stream_body()` | The method reads the body in pieces, with `ctx.request.stream()`, as a big file that goes to a disk. |
| `rate_limit(limit)` | How many requests each client may make. See [Rate Limiting](rate-limiting.md). |
| `helmet(helmet)` | The security headers. See [CORS and Security Headers](security-headers.md). |
| `summary(text)`, `description(text)`, `tags(tags)`, `security(name)`, `deprecated()`, `hide()` | What the [OpenAPI document](openapi.md) says of it. |

[HTTP Requests](requests.md) explains the limits of the body and `stream_body()`.

## Registering the Routes

`Server::listen()` checks your routes before it takes the first request, and so does each
request of your tests, which fails with the mistakes, so you never need to do it yourself.
When something is wrong, `Route::register()` gives every mistake at once, with the code
`E_ROUTE_DEFINITION`:

```rust standalone_crate
# use athenna::prelude::*;
Route::get("/users/:id", async |ctx: Context| ctx.response.send("one"));
Route::get("/users/:slug", async |ctx: Context| ctx.response.send("other"));
Route::get("/reports/:year-:month", async |ctx: Context| ctx.response.send(()));
Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).middleware("auth");
Route::head("/orders", async |ctx: Context| ctx.response.send(()));

let error = Route::register().err();

assert!(error.is_some_and(|error| error.code == "E_ROUTE_DEFINITION" && error.details.len() == 4));
```

The mistakes are:

- A path that cannot be read: a parameter mixed with text, as `/reports/:year-:month`, the
  same parameter twice, a `*` before the end, or an empty part, as `/orders//items`.
- Two routes of the same method and shape, even with other names for their parameters, as
  `/users/:id` and `/users/:slug`. A `Route::head()` at the path of a `Route::get()` is one
  too, as the `GET` route already answers `HEAD`.
- Two fallbacks of the same prefix.
- The name of a middleware, an interceptor or a terminator that does not exist, as `auth`
  above, or two of them with the same name.

## Listing Your Routes

`Route::list()` gives every route, as a `RouteJson`, in the order you created them:

```rust standalone_crate
# use athenna::prelude::*;
Route::group(|| {
    Route::get("/orders/:id", async |ctx: Context| ctx.response.send(json!({})))
        .name("admin.orders.show")
        .middleware("session");
})
.prefix("/admin");

let route = &Route::list()[0];

assert_eq!(route.url, "/admin/orders/:id");
assert_eq!(route.methods, ["GET", "HEAD"]);
assert_eq!(route.name.as_deref(), Some("admin.orders.show"));
assert_eq!(route.handler, "closure");
assert_eq!(route.middlewares.middlewares, ["session"]);
```

| Field | Description |
| --- | --- |
| `url` | The path, with the prefixes of its groups, as `/admin/orders/:id`. |
| `methods` | The methods, as `["GET", "HEAD"]`. |
| `name` | The name, when the route has one. |
| `handler` | The method that answers, as `OrderController::show`, or `closure`. |
| `middlewares` | A `MiddlewareRecord`, with the lists `middlewares`, `interceptors` and `terminators`. |

Each list of a `MiddlewareRecord` is in the order the list runs, the ones of every request
first. Each one is shown by the name that the route gave, as `session`, by the name of its
struct or function, as `RateLimit` or `authenticate`, or as `closure`. The routes of Swagger
UI are not in the list.

`Server::get_routes()` gives the same routes as text, one in each line, as
`GET, HEAD /orders/:id (orders.show)`.

### The `route:list` Command

The `route:list` command shows your routes in a table, with the methods, the path, the name
and the handler of each one, and `Not defined` for a route without a name. It loads your
application first, so it shows every route that your application creates:

```shell
cargo artisan route:list
```

`-v` adds three columns, with the middlewares, the interceptors and the terminators of each
route, in the order they run:

```shell
cargo artisan route:list -v
```

`--path` keeps the routes whose path has a text, and `--handler` the ones whose handler has
it. You may use both, and upper and lower case count:

```shell
cargo artisan route:list --path=admin --handler=OrderController
```

`--json` writes the list of `Route::list()` as JSON, for a script:

```shell
cargo artisan route:list --json
```
