# Controllers

> **TL;DR** A controller is a struct with `#[controller]` that groups the methods of one
> subject. It receives its services in fields of type `Inject<T>`, and `Route::resource()`
> creates the usual routes from its methods.

- [Introduction](#introduction)
- [Writing Controllers](#writing-controllers)
    - [Basic Controllers](#basic-controllers)
    - [Controllers and Routes](#controllers-and-routes)
- [Dependency Injection](#dependency-injection)
    - [Shared Controllers](#shared-controllers)
- [Resource Controllers](#resource-controllers)
    - [Partial Resource Routes](#partial-resource-routes)
    - [Nested Resources](#nested-resources)
    - [Options of a Resource](#options-of-a-resource)
- [Documenting Methods](#documenting-methods)
- [Typed Requests](#typed-requests)

## Introduction

As your application grows, the closures of your routes may move to controllers. A
controller is a struct that keeps together the methods of one subject: an `OrderController`
may list, show and create orders.

The routes say which method answers each request, with its prefix and its middlewares, so
a controller only does the work of each request.

## Writing Controllers

### Basic Controllers

A controller is a struct with `#[controller]`. Each of its methods takes `&self` and the
context of the request, `ctx: Context`, and returns `Result<Response>`, which
`ctx.response.send()` gives:

```rust
use athenna::prelude::*;

#[controller]
pub struct OrderController;

impl OrderController {
    pub async fn index(&self, ctx: Context) -> Result<Response> {
        ctx.response.send(json!([{ "id": 1 }]))
    }

    pub async fn show(&self, ctx: Context) -> Result<Response> {
        let id: u64 = ctx.request.param("id")?;

        ctx.response.send(json!({ "id": id }))
    }
}

Route::get("/orders", OrderController::index);
Route::get("/orders/:id", OrderController::show);
```

The context has the request, `ctx.request`, the response, `ctx.response`, the values that
the middlewares shared, `ctx.data`, and the [session](session.md), `ctx.session`. You may
also take it apart:

```rust
# use athenna::prelude::*;
# #[controller]
# pub struct OrderController;
impl OrderController {
    pub async fn index(&self, Context { request, response, .. }: Context) -> Result<Response> {
        response.send(json!({ "path": request.base_url() }))
    }
}
```

### Controllers and Routes

A route points to the method, as `OrderController::show`, so the compiler checks that the
controller and the method exist. An error that the method returns becomes the response,
with its status:

```rust standalone_crate
# use athenna::prelude::*;
#[controller]
pub struct OrderController;

impl OrderController {
    pub async fn show(&self, ctx: Context) -> Result<Response> {
        let id: u64 = ctx.request.param("id")?;

        ctx.response.send(json!({ "id": id }))
    }

    pub async fn close(&self, _: Context) -> Result<Response> {
        Err(ForbiddenException::new("The order is already closed."))
    }
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders/:id", OrderController::show);
Route::post("/orders/:id/close", OrderController::close);

let request = TestRequest::new();

request
    .get("/orders/7")
    .await
    .assert_body_deep_equal(json!({ "id": 7 }));
request
    .post("/orders/7/close")
    .await
    .assert_status_code(403)
    .assert_body_contains(json!({ "code": "E_FORBIDDEN_ERROR" }));
# }
```

See [Routing](routing.md) for the paths, the groups and the middlewares of the routes, and
[HTTP Responses](responses.md) for what a method may answer.

## Dependency Injection

A controller is a service of the [service container](../../ioc/guide/container.md), so it
receives the services it needs in fields of type `Inject<T>`, and values of the
configuration with [`#[value]`](../../ioc/guide/container.md#reading-the-configuration):

```rust standalone_crate
# use athenna::prelude::*;
#[service]
pub struct Prices {
    #[value("app.fee", default = 5)]
    fee: u32,
}

impl Prices {
    pub fn total(&self, cents: u32) -> u32 {
        cents + self.fee
    }
}

#[controller]
pub struct OrderController {
    prices: Inject<Prices>,

    #[value("app.name")]
    shop: String,
}

impl OrderController {
    pub async fn show(&self, ctx: Context) -> Result<Response> {
        ctx.response.send(json!({ "shop": self.shop, "total": self.prices.total(1990) }))
    }
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders/:id", OrderController::show);

TestRequest::new()
    .get("/orders/7")
    .await
    .assert_body_deep_equal(json!({ "shop": "Athenna", "total": 1995 }));
# }
```

The container creates a new controller for each request, so a field never carries a value
from one request to the next.

### Shared Controllers

A controller whose fields are only services and configuration may be created once and
shared by every request, with `#[controller(singleton)]`:

```rust
# use athenna::prelude::*;
# #[service]
# pub struct Prices;
#[controller(singleton)]
pub struct PriceController {
    prices: Inject<Prices>,
}
```

`singleton` goes on the struct: `#[controller]` on the `impl` takes nothing.

## Resource Controllers

`Route::resource()` creates the routes of a resource from the methods of its controller.
Write `#[controller]` on the `impl` of the controller too, so the routes find its methods:

```rust standalone_crate
# use athenna::prelude::*;
#[controller]
pub struct OrderController;

#[controller]
impl OrderController {
    pub async fn index(&self, ctx: Context) -> Result<Response> {
        ctx.response.send(json!([{ "id": 1 }]))
    }

    pub async fn store(&self, ctx: Context) -> Result<Response> {
        ctx.response.status(201).send(ctx.request.body())
    }

    pub async fn show(&self, ctx: Context) -> Result<Response> {
        let id: u64 = ctx.request.param("id")?;

        ctx.response.send(json!({ "id": id }))
    }
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::resource::<OrderController>("orders");

let request = TestRequest::new();

request
    .post("/orders")
    .body(json!({ "item": "book" }))
    .await
    .assert_status_code(201);
request
    .get("/orders/7")
    .await
    .assert_body_deep_equal(json!({ "id": 7 }));
request.put("/orders/7").await.assert_status_code(404);

let names: Vec<Option<String>> = Route::list().into_iter().map(|route| route.name).collect();

assert_eq!(
    names,
    [
        Some("OrderController.index".to_string()),
        Some("OrderController.store".to_string()),
        Some("OrderController.show".to_string()),
    ]
);
# }
```

Each method of the controller with the name of an action becomes a route. A method that
the controller does not have creates no route, as `update` above, so its request answers
404:

| Method | Path | Action | Name |
| --- | --- | --- | --- |
| `GET`, `HEAD` | `/orders` | `index` | `OrderController.index` |
| `POST` | `/orders` | `store` | `OrderController.store` |
| `GET`, `HEAD` | `/orders/:id` | `show` | `OrderController.show` |
| `PUT` | `/orders/:id` | `update` | `OrderController.update` |
| `DELETE` | `/orders/:id` | `delete` | `OrderController.delete` |

A controller of a resource may have other methods too, for routes of their own, as
`Route::post("/orders/:id/close", OrderController::close)`.

### Partial Resource Routes

You may keep only some of the routes with `only()`, or leave some out with `except()`:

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
# #[controller]
# pub struct InvoiceController;
# #[controller]
# impl InvoiceController {
#     pub async fn index(&self, ctx: Context) -> Result<Response> {
#         ctx.response.send(json!([]))
#     }
# }
Route::resource::<OrderController>("orders").only([RouteResourceType::Index, RouteResourceType::Show]);
Route::resource::<InvoiceController>("invoices").except([RouteResourceType::Delete]);
```

### Nested Resources

A dot nests a resource in another: `users.invoices` creates the routes of
`/users/:user_id/invoices`, whose methods read the parameter of the parent too:

```rust standalone_crate
# use athenna::prelude::*;
#[controller]
pub struct InvoiceController;

#[controller]
impl InvoiceController {
    pub async fn show(&self, ctx: Context) -> Result<Response> {
        let user: u64 = ctx.request.param("user_id")?;
        let id: u64 = ctx.request.param("id")?;

        ctx.response.send(json!({ "user": user, "id": id }))
    }
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::resource::<InvoiceController>("users.invoices");

TestRequest::new()
    .get("/users/3/invoices/7")
    .await
    .assert_body_deep_equal(json!({ "user": 3, "id": 7 }));
# }
```

The names of the routes are the same as those of a resource that is not nested, as
`InvoiceController.show`.

### Options of a Resource

A resource takes most of the options of a route, for each of its routes. It has no prefix
of its own, so you may put it in a [group](routing.md#route-groups), which also gives it the
middlewares of the group:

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
Route::group(|| {
    Route::resource::<OrderController>("orders")
        .rate_limit(RateLimit::per_minute(60))
        .tags(["orders"]);
})
.prefix("/admin")
.middleware("session");
```

| Method | Description |
| --- | --- |
| `only(actions)`, `except(actions)` | Keep only some routes, or leave some out. |
| `middleware(m)`, `interceptor(i)`, `terminator(t)` | What runs around each route, after the ones of its groups. See [Middleware](middleware.md). |
| `body_limit(bytes)`, `upload_limit(bytes)`, `timeout(time)` | The [limits](routing.md#route-options) of each route. |
| `rate_limit(limit)` | How many requests each client may make. See [Rate Limiting](rate-limiting.md). |
| `helmet(helmet)` | The security headers. See [CORS and Security Headers](security-headers.md). |
| `tags(tags)`, `security(name)` | What the [OpenAPI document](openapi.md) says of each route. |

## Documenting Methods

The `///` of each method of an `impl` with `#[controller]` describes its routes in the
[OpenAPI document](openapi.md): the first paragraph is the summary, and the rest is the
description:

```rust standalone_crate
# use athenna::prelude::*;
#[controller]
pub struct OrderController;

#[controller]
impl OrderController {
    /// List the orders.
    ///
    /// The newest orders come first.
    pub async fn index(&self, ctx: Context) -> Result<Response> {
        ctx.response.send(json!([]))
    }
}

# fn main() {
Route::get("/orders", OrderController::index);

let operation = &Server::get_swagger()["paths"]["/orders"]["get"];

assert_eq!(operation["summary"], "List the orders.");
assert_eq!(operation["description"], "The newest orders come first.");
# }
```

So the comment that explains a method to your team also explains its route to the clients
of your API. A route that says `.summary()` or `.description()` keeps its own text. Without
`#[controller]` on the `impl`, a route still answers with the method, but has no summary.

## Typed Requests

A method may take `ctx: Context<Schema>`, where the schema is a struct with
`#[derive(RouteSchema)]` that says the parts that the route expects. They are validated
before the method runs, and the method reads them already typed:

```rust standalone_crate
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct NewOrder {
    #[validate(min_length(2))]
    pub item: String,
    pub quantity: u32,
}

#[derive(RouteSchema)]
pub struct StoreOrder {
    body: NewOrder,
}

#[controller]
pub struct OrderController;

impl OrderController {
    pub async fn store(&self, ctx: Context<StoreOrder>) -> Result<Response> {
        let order = ctx.request.body();

        ctx.response
            .status(201)
            .send(json!({ "item": order.item, "quantity": order.quantity }))
    }
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::post("/orders", OrderController::store);

let request = TestRequest::new();

request
    .post("/orders")
    .body(json!({ "item": "book", "quantity": 2 }))
    .await
    .assert_status_code(201);
request
    .post("/orders")
    .body(json!({ "item": "b" }))
    .await
    .assert_status_code(422);
# }
```

A request that does not fit never reaches the method: it answers 422, with every problem
at once, and a form of a page with a session goes back to the page instead, as
[HTTP Session](session.md#validation-errors-and-old-input) explains. Each method of a
resource may have a schema of its own, and a closure may take `Context<Schema>` too. See
[HTTP Requests](requests.md) for the parts of a schema, and
[Validation](../../validator/guide/validation.md) for the rules of its fields.
