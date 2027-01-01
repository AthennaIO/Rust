# Middleware

> **TL;DR** A middleware runs before the method of a route and may refuse the request. An
> interceptor changes the body of the answer, and a terminator runs after the answer was
> sent. Give them to a route, to a group or to every request.

- [Introduction](#introduction)
- [Defining Middleware](#defining-middleware)
    - [Stopping the Request](#stopping-the-request)
    - [Running Around the Method](#running-around-the-method)
    - [Services in Middleware](#services-in-middleware)
- [Closures and Functions](#closures-and-functions)
    - [Middleware Parameters](#middleware-parameters)
- [Registering Middleware](#registering-middleware)
    - [Assigning Middleware to Routes](#assigning-middleware-to-routes)
    - [Global Middleware](#global-middleware)
    - [Ordering](#ordering)
- [Sharing Data With the Method](#sharing-data-with-the-method)
- [Interceptors](#interceptors)
- [Terminators](#terminators)
- [The Middleware of Athenna](#the-middleware-of-athenna)
- [Listing the Middleware of Each Route](#listing-the-middleware-of-each-route)

## Introduction

Middleware inspect and filter the requests that reach your application. A middleware may
refuse a request without a valid token, add a header to every answer, or measure how long
a method took. Athenna has three kinds of them, and each one receives the context of the
request, `ctx`, as your methods do:

| Kind | When it runs |
| --- | --- |
| Middleware | Before the method of the route, or around it. |
| [Interceptor](#interceptors) | After the method, to change the body of the answer. |
| [Terminator](#terminators) | After the answer was sent, so the client does not wait for it. |

## Defining Middleware

A middleware is a struct with `#[middleware]` that implements `Middleware`. Its `handle`
method receives the context, and returns `Ok(())` to let the request go on:

```rust standalone_crate
use athenna::prelude::*;

#[middleware(name = "auth")]
pub struct Authenticate;

impl Middleware for Authenticate {
    async fn handle(&self, ctx: Context) -> Result<()> {
        if ctx.request.header("authorization").is_none() {
            return Err(UnauthorizedException::new("Send a token."));
        }

        Ok(())
    }
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).middleware("auth");

let request = TestRequest::new();

request.get("/orders").await.assert_status_code(401);
request.get("/orders").header("Authorization", "Bearer 7").await.assert_status_code(200);
# }
```

A route uses it by its name. Without `name`, the name is the one of the struct in snake
case, so a plain `#[middleware]` on `Authenticate` is `authenticate`. A name that no
middleware has, or two middleware with the same name, stop the server from starting with
an `E_ROUTE_DEFINITION` error that lists every mistake.

### Stopping the Request

An error stops the request, and the [exception handler](errors.md) answers it, as the 401
above. A middleware may also answer by itself, as with a redirect. Once `ctx.response`
sent an answer, the middleware after it and the method do not run:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/dashboard", async |ctx: Context| ctx.response.send("Welcome!")).middleware(
    async |ctx: Context| {
        if ctx.request.header("authorization").is_none() {
            ctx.response.redirect_to("/login")?;
        }

        Ok(())
    },
);

TestRequest::new().get("/dashboard").await.assert_redirect_to("/login");
# }
```

### Running Around the Method

A middleware may run the rest of the request in the middle of its own code with
`ctx.next().await`: the middleware after it, the method, and the exception handler when
something fails. The code after it sees the answer:

```rust standalone_crate
# use athenna::prelude::*;
use std::time::Instant;

#[middleware(name = "timing")]
pub struct Timing;

impl Middleware for Timing {
    async fn handle(&self, ctx: Context) -> Result<()> {
        let started = Instant::now();

        ctx.next().await;

        let took = started.elapsed().as_millis();

        ctx.response.header("Server-Timing", format!("app;dur={took}"));

        Ok(())
    }
}
#
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).middleware("timing");
#
# TestRequest::new().get("/orders").await.assert_header_contains_key("server-timing");
# }
```

When `ctx.next()` comes back, the answer is already given: an error of the method is
already the answer of the exception handler, so `ctx.response.status_code()` and
`ctx.response.body()` tell what the client receives. `status()` and `send()` change nothing
anymore, but `header()` still writes. An error that the middleware returns after
`ctx.next()` takes the place of the answer.

`ctx.next()` runs the rest only once. A middleware that never calls it runs before the
method, and the request goes on when it returns.

The rest runs in the same task, so a scope that the middleware opens around `ctx.next()`,
as one of `tokio::task_local!`, covers the method and the exception handler too:

```rust standalone_crate
# use athenna::prelude::*;
tokio::task_local! {
    static TENANT: String;
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders", async |ctx: Context| {
    let tenant = TENANT.try_with(Clone::clone).unwrap_or_default();

    ctx.response.send(json!({ "tenant": tenant }))
})
.middleware(async |ctx: Context| {
    let tenant = ctx.request.header("x-tenant").unwrap_or("public").to_string();

    TENANT.scope(tenant, ctx.next()).await;

    Ok(())
});

TestRequest::new()
    .get("/orders")
    .header("X-Tenant", "lima")
    .await
    .assert_body_deep_equal(json!({ "tenant": "lima" }));
# }
```

### Services in Middleware

A struct with `#[middleware]` is a [service](../../ioc/guide/container.md) of the
container, created again for each request, so its fields may receive other services with
`Inject<T>`. Add `singleton` to share one middleware with every request:

```rust standalone_crate
# use athenna::prelude::*;
#[service]
pub struct Tokens;

impl Tokens {
    pub fn is_valid(&self, token: &str) -> bool {
        token.starts_with("Bearer ")
    }
}

#[middleware(name = "auth", singleton)]
pub struct Authenticate {
    tokens: Inject<Tokens>,
}

impl Middleware for Authenticate {
    async fn handle(&self, ctx: Context) -> Result<()> {
        let token = ctx.request.header("authorization").unwrap_or_default();

        if !self.tokens.is_valid(token) {
            return Err(UnauthorizedException::new("The token is not valid."));
        }

        Ok(())
    }
}
#
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).middleware("auth");
#
# TestRequest::new().get("/orders").header("Authorization", "Basic 7").await.assert_status_code(401);
# }
```

## Closures and Functions

A middleware does not need a struct: a closure or an `async fn` that receives the context
works too. Give it to the route as a value, instead of a name:

```rust
# use athenna::prelude::*;
async fn require_api_key(ctx: Context) -> Result<()> {
    if ctx.request.header("x-api-key").is_none() {
        return Err(UnauthorizedException::new("Send an API key."));
    }

    Ok(())
}

Route::get("/invoices", async |ctx: Context| ctx.response.send(json!([])))
    .middleware(require_api_key)
    .middleware(async |ctx: Context| {
        ctx.response.header("X-Area", "billing");

        Ok(())
    });
```

A struct that implements `Middleware` may be given as a value as well, without the
attribute, as `.middleware(StartSession)`.

### Middleware Parameters

A middleware that needs a value, as the permission that a route asks for, is a function
that returns the middleware. The closure is called in each request, and gives each one its
own copy of the value:

```rust standalone_crate
# use athenna::prelude::*;
pub fn can(permission: &str) -> impl Middleware {
    let permission = permission.to_string();

    move |ctx: Context| {
        let permission = permission.clone();

        async move {
            let granted = ctx.data.get::<Vec<String>>("permissions")?;

            if !granted.contains(&permission) {
                return Err(ForbiddenException::new("You may not do it."));
            }

            Ok(())
        }
    }
}
#
# #[middleware(name = "auth")]
# pub struct Authenticate;
#
# impl Middleware for Authenticate {
#     async fn handle(&self, ctx: Context) -> Result<()> {
#         ctx.data.set("permissions", vec!["orders:read".to_string()]);
#
#         Ok(())
#     }
# }

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::post("/orders", async |ctx: Context| ctx.response.status(201).send(json!({})))
    .middleware("auth")
    .middleware(can("orders:write"));

TestRequest::new().post("/orders").await.assert_status_code(403);
# }
```

Here `auth` wrote the permissions of the user to [`ctx.data`](#sharing-data-with-the-method),
so `can` runs after it.

## Registering Middleware

### Assigning Middleware to Routes

`.middleware()` takes a name, a value or a closure, on a route, on a group, or on the routes
of `Route::resource()`. The middleware of a group run for each of its routes:

```rust standalone_crate
# use athenna::prelude::*;
# #[middleware(name = "auth")]
# pub struct Authenticate;
#
# impl Middleware for Authenticate {
#     async fn handle(&self, _: Context) -> Result<()> {
#         Ok(())
#     }
# }
#
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::group(|| {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    Route::get("/invoices", async |ctx: Context| ctx.response.send(json!([])));
})
.prefix("/admin")
.middleware("auth");
#
# TestRequest::new().get("/admin/orders").await.assert_status_code(200);
# }
```

### Global Middleware

Some middleware run in every request, even in one that no route answers, as a 404. You may
give one to `Server::middleware()`, as a value or a closure, or add `global` to the
attribute:

```rust standalone_crate
# use athenna::prelude::*;
#[middleware(global)]
pub struct Maintenance;

impl Middleware for Maintenance {
    async fn handle(&self, _: Context) -> Result<()> {
        if env("MAINTENANCE", false) {
            return Err(ServiceUnavailableException::new("Back in a minute."));
        }

        Ok(())
    }
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Server::middleware(async |ctx: Context| {
    ctx.response.header("X-Served-By", "web-1");

    Ok(())
});

Env::set("MAINTENANCE", "true");

TestRequest::new()
    .get("/missing")
    .await
    .assert_status_code(503)
    .assert_header_contains(json!({ "x-served-by": "web-1" }));
# }
```

A route never names a global middleware: it already runs, so the name is not found.

### Ordering

The middleware of a request run in this order, and each list in the order of its calls:

1. The ones of `Server::middleware()`.
2. The structs with `global`, in the order of their names, as `a-cors` before `b-auth`.
3. The ones of the outer group.
4. The ones of the inner group.
5. The ones of the route.

So, for `POST /admin/orders` below, `StartSession` runs first, then `auth`, `csrf` and
`can("orders:write")`:

```rust standalone_crate
# use athenna::prelude::*;
# pub fn can(_: &str) -> impl Middleware {
#     async |_: Context| Ok(())
# }
Server::middleware(StartSession);

Route::group(|| {
    Route::group(|| {
        Route::post("/orders", async |ctx: Context| ctx.response.status(201).send(json!({})))
            .middleware(can("orders:write"));
    })
    .middleware("csrf");
})
.prefix("/admin")
.middleware("auth");

let order = &Route::list()[0].middlewares.middlewares;

assert_eq!(order, &["StartSession", "auth", "csrf", "closure"]);
```

Interceptors and terminators follow the same order.

## Sharing Data With the Method

`ctx.data` carries values from a middleware to the method, by name. A value is
`Serialize`, so the [log of the request](server.md#the-request-log) has it too:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/me", async |ctx: Context| {
    let account = ctx.data.get::<String>("account")?;

    ctx.response.send(json!({ "account": *account }))
})
.middleware(async |ctx: Context| {
    ctx.data.set("account", "lima".to_string());

    Ok(())
});

TestRequest::new().get("/me").await.assert_body_deep_equal(json!({ "account": "lima" }));
# }
```

`get()` fails with a 500 when the value is missing, or when it was written with another
type. `ctx.data.has(key)` tells if it is there. A route may also give a value before its
middleware run, as the permission that a middleware checks, with `.data(key, value)`.

## Interceptors

An interceptor changes the body of the answer after the method, as an envelope around
every answer of an API. It reads the body with `ctx.response.body()` and returns the new
one:

```rust standalone_crate
# use athenna::prelude::*;
#[interceptor(name = "envelope")]
pub struct Envelope;

impl Interceptor for Envelope {
    async fn intercept(&self, ctx: Context) -> Result<Value> {
        Ok(json!({
            "status": ctx.response.status_code(),
            "data": ctx.response.body(),
        }))
    }
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders", async |ctx: Context| ctx.response.send(json!([1, 2])))
    .interceptor("envelope");

TestRequest::new()
    .get("/orders")
    .await
    .assert_body_deep_equal(json!({ "status": 200, "data": [1, 2] }));
# }
```

A text that an interceptor returns keeps the type of content of the answer, and any other
value becomes JSON. An empty answer, bytes and files pass untouched. An interceptor may
still write headers with `ctx.response.header()`.

The answer of an error passes through the interceptors too, so the envelope above also
wraps a `NotFoundException` of the method. An interceptor that fails gives its error to the
exception handler, and the interceptors run once more, on the answer of the error.

Interceptors take `name`, `global` and `singleton` as middleware do. Give them to a route, a
group or a resource with `.interceptor()`, and to every request with `Server::intercept()`.
A closure works as well:

```rust standalone_crate
# use athenna::prelude::*;
Server::intercept(async |ctx: Context| Ok(json!({ "data": ctx.response.body() })));
```

## Terminators

A terminator runs after the answer was sent, so the client does not wait for it, as for a
metric or an audit. It sees the status that was sent, and `ctx.response.response_time()`,
the time until the body was sent:

```rust standalone_crate
# use athenna::prelude::*;
#[terminator(name = "slow")]
pub struct SlowRequests;

impl Terminator for SlowRequests {
    async fn terminate(&self, ctx: Context) -> Result<()> {
        if ctx.response.response_time().as_secs() >= 2 {
            Log::warn(format!("{} took too long", ctx.request.base_url()));
        }

        Ok(())
    }
}

Route::get("/reports", async |ctx: Context| ctx.response.send(json!([]))).terminator("slow");
```

A terminator runs even when the client went away before the answer. Its error goes to the
`exception` log and changes nothing, and it is too late for headers. Terminators take the
same options as middleware, `.terminator()` gives them to routes, groups and resources, and
`Server::terminate()` to every request:

```rust standalone_crate
# use athenna::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};

static FAILURES: AtomicU64 = AtomicU64::new(0);

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Server::terminate(async |ctx: Context| {
    if ctx.response.status_code() >= 500 {
        FAILURES.fetch_add(1, Ordering::Relaxed);
    }

    Ok(())
});
#
# Route::get("/reports", async |_: Context| -> Result<Response> {
#     Err(Exception::new("The reports are not ready."))
# });
#
# TestRequest::new().get("/reports").await.assert_status_code(500);
# assert_eq!(FAILURES.load(Ordering::Relaxed), 1);
# }
```

## The Middleware of Athenna

Athenna has these named middleware:

| Name | Middleware | What it does |
| --- | --- | --- |
| `session` | `StartSession` | Gives the route a [session](session.md). |
| `csrf` | `PreventRequestForgery` | Refuses the forms of other sites: [CSRF Protection](csrf.md). |
| `signed_url` | `ValidateSignature` | Refuses a URL whose [signature](urls.md#signed-urls) does not match. |

A struct of your own with one of these names, as `#[middleware(name = "csrf")]`, takes the
place of the one of Athenna. The structs may also be given as values, as
`Server::middleware(StartSession)`.

## Listing the Middleware of Each Route

The `route:list` command, with `-v`, shows the middleware, the interceptors and the
terminators of each route, in the order they run, the global ones first:

```shell
cargo artisan route:list -v
```

A named middleware shows its name, a value the name of its struct, as `StartSession`, and a
closure `closure`. `Route::list()` gives the same lists in code, as in the
[ordering](#ordering) above. See [Routing](routing.md) for the other options of the command.
