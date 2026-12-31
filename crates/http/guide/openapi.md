# OpenAPI and Swagger

> **TL;DR** Athenna writes the OpenAPI 3.1 document from your routes and their
> `RouteSchema`, so it never falls behind the code. Turn on the feature `swagger` to read
> it and try your API at `/docs`.

- [Introduction](#introduction)
- [Describing Routes](#describing-routes)
    - [Route Schemas](#route-schemas)
    - [Responses](#responses)
    - [Summaries and Descriptions](#summaries-and-descriptions)
    - [Tags, Security and Deprecated Routes](#tags-security-and-deprecated-routes)
    - [Hiding Routes](#hiding-routes)
- [Configuration](#configuration)
    - [Security Schemes](#security-schemes)
- [Reading the Document](#reading-the-document)
- [Swagger UI](#swagger-ui)
    - [Configuring Swagger UI](#configuring-swagger-ui)

## Introduction

Athenna writes an [OpenAPI 3.1](https://spec.openapis.org/oas/v3.1.0) document of your API
from what your routes already have: the `RouteSchema` of each method, its `///`, its name and
its path. You never write the document by hand, so it never falls behind the code.

With the feature `swagger`, your application also serves Swagger UI at `/docs`, where you
may read the document and send requests to your API. The feature `yaml` adds the document in
YAML:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["http", "swagger", "yaml"] }
```

## Describing Routes

### Route Schemas

A `RouteSchema` says what a route expects of a request and what it answers. Its fields are
the parts of the request, `params`, `query`, `body` and `headers`, each one a type with
`#[derive(Validate)]`, and each `#[response(..)]` is an answer. The same schema that
validates the request also describes the route:

```rust standalone_crate
use athenna::prelude::*;
use serde::Serialize;

#[derive(Debug, Validate)]
pub struct OrderParams {
    /// The id of the order.
    pub id: u64,
}

/// A new item of an order.
#[derive(Debug, Validate)]
pub struct NewItem {
    #[validate(min_length(2))]
    pub name: String,
    pub quantity: u32,
}

/// An order, as the API returns it.
#[derive(Serialize, Schema)]
pub struct Order {
    pub id: u64,
    pub items: u32,
}

#[derive(RouteSchema)]
#[response(201, body = Order)]
#[response(404, description = "There is no order with this id.")]
pub struct AddItem {
    params: OrderParams,
    body: NewItem,
}

async fn add_item(ctx: Context<AddItem>) -> Result<Response> {
    let id = ctx.request.params().id;
    let items = ctx.request.body().quantity;

    ctx.response.status(201).send(Order { id, items })
}

# fn main() {
Route::post("/orders/:id/items", add_item).name("orders.items.store");

let document = Server::get_swagger();
let operation = &document["paths"]["/orders/{id}/items"]["post"];

assert_eq!(document["openapi"], "3.1.0");
assert_eq!(operation["operationId"], "orders.items.store");
assert_eq!(operation["parameters"][0]["description"], "The id of the order.");
assert_eq!(operation["responses"]["201"]["description"], "An order, as the API returns it.");
assert!(operation["responses"]["422"].is_object());
# }
```

The path `/orders/:id` is written `/orders/{id}`, and the name of the route is its
`operationId`. A route with more than one method has the method after its name, as
`search.get` and `search.post`. A `GET` route also answers `HEAD`, but the document lists only
the `GET`.

Each part goes to its place in the document:

| Field | In the document |
| --- | --- |
| `params` | The parameters of the path, always required. A parameter of the path that the type does not have is a text. |
| `query` | The parameters of the query, required as the type says, so an `Option` may be left out. An object is sent with brackets, as `filter[status]=paid`. |
| `headers` | The parameters of the headers, but the ones that carry a [security scheme](#security-schemes). |
| `body` | The body of the request, as JSON, or as `multipart/form-data` when it has an `UploadedFile`. |

The `///` of your types and of their fields become their descriptions, and the rules become
keywords, as `minLength`. [Validation](../../validator/guide/validation.md#json-schema) shows
the schema of each type, and how to give a field an example.

### Responses

Each `#[response(..)]` takes a status, as `201`, a range, as `"2xx"`, or `default`. Then,
optionally, `body = Type`, a type with `#[derive(Schema)]` as
[Describing Responses](../../validator/guide/validation.md#describing-responses) shows, and
`description = ".."`:

| You write | The document says |
| --- | --- |
| No `#[response(..)]` | A `200` without a body. |
| `#[response(201, body = Order)]` | A `201` with the JSON of `Order`. A list is `body = Vec<Order>`. |
| `#[response(404)]` | A `404` with the body of an error. Every status from 400 does the same, and so do `"4xx"`, `"5xx"` and `default`. |
| `#[response(204)]` | A `204` without a body. |

The description of an answer is the `description = ".."`, or else the `///` of its type, or
else the name of the status, as `Created`. A route that validates a part of the request also
has a `422` with the body of a validation error, unless it says its own.

The type of an answer also shapes what the route sends: `send()` passes the body through the
schema of `Order`, so the fields that `Order` does not have stay out. A body that does not fit
the schema is sent as it is.

### Summaries and Descriptions

On a method of a [controller](controllers.md), the first paragraph of its `///` is the summary
of the route, and the rest is its description, in Markdown:

```rust standalone_crate
# use athenna::prelude::*;
#[controller]
pub struct OrderController;

#[controller]
impl OrderController {
    /// List the orders.
    ///
    /// The newest come first, 20 on each page.
    pub async fn index(&self, ctx: Context) -> Result<Response> {
        ctx.response.send(json!([]))
    }
}

# fn main() {
Route::get("/orders", OrderController::index);

let operation = &Server::get_swagger()["paths"]["/orders"]["get"];

assert_eq!(operation["summary"], "List the orders.");
assert_eq!(operation["description"], "The newest come first, 20 on each page.");
# }
```

The lines of the first paragraph are joined with a space, so a long summary may take two
lines. A method with generics, or with an `impl Trait` argument, has no summary from its
`///`.

A closure has no `///`, so you may give it a summary and a description with `summary()` and
`description()`. On a method of a controller, they take the place of its `///`:

```rust
# use athenna::prelude::*;
Route::get("/health", async |ctx: Context| ctx.response.send("ok"))
    .summary("Tell if the server is up")
    .description("Answers `ok` while the server takes requests.");
```

### Tags, Security and Deprecated Routes

Swagger UI shows the routes of each tag together. You may tag a route, a group or a resource
with `tags()`, and say which [security scheme](#security-schemes) it needs with `security()`:

```rust
# use athenna::prelude::*;
Route::group(|| {
    Route::get("/invoices", async |ctx: Context| ctx.response.send(json!([])));
    Route::get("/v1/invoices", async |ctx: Context| ctx.response.send(json!([]))).deprecated();
})
.tags(["invoices"])
.security("bearer");
```

| Method | Goes on | Description |
| --- | --- | --- |
| `summary(text)` | Routes | The summary of the route. |
| `description(text)` | Routes | The description of the route, in Markdown. |
| `tags([..])` | Routes, groups and resources | Puts the route under these tags. |
| `security(name)` | Routes, groups and resources | The route needs this security scheme. With more than one, any of them is enough. |
| `deprecated()` | Routes | Marks the route as deprecated. It still answers. |
| `hide()` | Routes | Leaves the route out of the document. It still answers. |

### Hiding Routes

Some routes are not for the clients of your API, as the webhooks of a payment service. You
may leave one out of the document with `hide()`:

```rust
# use athenna::prelude::*;
Route::post("/webhooks/payments", async |ctx: Context| ctx.response.send(())).hide();
```

The [fallback](routing.md) of your routes is never in the document either.

## Configuration

The section `openapi` says what the document tells of the whole API. You may write it with a
function with `#[config]`, as [Sections Built With
Code](../../config/guide/configuration.md#sections-built-with-code) shows:

```rust standalone_crate
# use athenna::prelude::*;
#[config]
fn openapi() -> OpenApiConfig {
    OpenApiConfig {
        title: Some("Orders API".to_string()),
        servers: vec!["https://api.example.com".to_string()],
        tags: vec![OpenApiTag::new("orders").description("Create and follow orders.")],
        external_docs: Some(
            ExternalDocs::new("https://example.com/docs").description("The guide of the API."),
        ),
        ..OpenApiConfig::default()
    }
}

let document = Server::get_swagger();

assert_eq!(document["info"]["title"], "Orders API");
assert_eq!(document["servers"][0]["url"], "https://api.example.com");
```

| Field | Description |
| --- | --- |
| `title` | The title of the API. Without it, `app.name`, from `APP_NAME`. |
| `version` | The version of the API. Without it, `app.version`, from `APP_VERSION`. |
| `description` | What the API does, in Markdown. Without it, `app.description`, from `APP_DESCRIPTION`. |
| `servers` | The URLs where the API answers. |
| `tags` | The tags of the routes, with what each one means, in the order Swagger UI shows them. |
| `security_schemes` | The ways to authenticate, by name. |
| `security` | The names of the security schemes that every route needs. |
| `external_docs` | A page with more about the API. |

### Security Schemes

A security scheme is a way to authenticate. Swagger UI asks for it once, and sends it with
each request. Name your schemes in `security_schemes`, and use the names in `security()` of
your routes, or in `security` for every route:

```rust standalone_crate
# use athenna::prelude::*;
#[config]
fn openapi() -> OpenApiConfig {
    OpenApiConfig {
        security_schemes: OpenApiConfig::security_schemes([
            ("bearer", SecurityScheme::bearer().bearer_format("JWT")),
            ("apiKey", SecurityScheme::api_key("X-Api-Key").description("The key of the account.")),
        ]),
        ..OpenApiConfig::default()
    }
}

Route::get("/me", async |ctx: Context| ctx.response.send(json!({}))).security("bearer");

let document = Server::get_swagger();

assert_eq!(document["paths"]["/me"]["get"]["security"], json!([{ "bearer": [] }]));
assert_eq!(document["components"]["securitySchemes"]["bearer"]["bearerFormat"], "JWT");
```

| Scheme | Description |
| --- | --- |
| `SecurityScheme::bearer()` | A token in `Authorization: Bearer <token>`. `bearer_format("JWT")` says its format. |
| `SecurityScheme::basic()` | A user and a password in `Authorization: Basic <base64>`. |
| `SecurityScheme::api_key(name)` | A key in the header with this name. `in_query()` and `in_cookie()` move it. |
| `SecurityScheme::from(json!(..))` | Any other scheme of OpenAPI, as `oauth2`, written as its JSON. |

Each one may say what it asks for with `description()`. The header of a scheme, as
`Authorization` or `X-Api-Key`, is not listed as a parameter of the routes, since Swagger UI
already sends it.

## Reading the Document

You may read the document in your code with `Server::get_swagger()`, as JSON, and with
`Server::get_swagger_yaml()`, as YAML, with the feature `yaml`. They need no feature
`swagger`, so you may write the document to a file, or check it in a test:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Route::get("/health", async |ctx: Context| ctx.response.send("ok"))
    .summary("Tell if the server is up");

let document = Server::get_swagger();
let yaml = Server::get_swagger_yaml()?;

assert_eq!(document["paths"]["/health"]["get"]["summary"], "Tell if the server is up");
assert!(yaml.starts_with("openapi: \"3.1.0\""));
# Ok(())
# }
```

## Swagger UI

With the feature `swagger`, your application answers these paths. The files of Swagger UI
come inside Athenna, so the page loads them from your application, never from another site:

| Path | Answers |
| --- | --- |
| `/docs` | The page of Swagger UI. |
| `/docs/json` | The OpenAPI document, in JSON. |
| `/docs/yaml` | The OpenAPI document, in YAML, with the feature `yaml`. |
| `/docs/static/` | The files of the page. |

So a test may read them as any page of your application:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).summary("List the orders");

let request = TestRequest::new();

request
    .get("/docs")
    .await
    .assert_status_code(200)
    .assert_header_contains_key("Content-Security-Policy");

request
    .get("/docs/json")
    .await
    .assert_body_contains(json!({
        "paths": { "/orders": { "get": { "summary": "List the orders" } } },
    }));
# }
```

The paths of Swagger UI are not routes of your application: they are not in
`Route::list()` nor in the document. The global middlewares of the server run before them, as
before any route.

A route of your application at one of these paths takes its place, as a redirect of `/docs`
to the guide of your API. A route with `*`, as `/*`, does not hide them:

```rust
# use athenna::prelude::*;
Route::redirect("/docs", "https://example.com/docs", 301);
```

### Configuring Swagger UI

Swagger UI reads `http.swagger`:

| Field | Default | Description |
| --- | --- | --- |
| `enabled` | `true` | Answer Swagger UI and the document. |
| `route_prefix` | `/docs` | The path of the page. The document and the files are under it. |
| `static_csp` | `true` | Send a `Content-Security-Policy` of its own with each answer, that only lets in the files of the page. Without it, the answers have the policy of `http.helmet`. |

You may move the page to another path, or turn it off, as in an application whose API is not
public:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
Config::set("http.swagger.route_prefix", "/api/docs")?;

let request = TestRequest::new();

request.get("/api/docs/json").await.assert_status_code(200);

Config::set("http.swagger.enabled", false)?;

request.get("/api/docs/json").await.assert_status_code(404);
# Ok(())
# }
```
