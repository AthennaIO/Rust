# URL Generation

> **TL;DR** Name a route with `name()` and build its address with `Route::url()`, so a
> link never breaks when the path changes. `Route::signed_url()` makes a link that nobody
> can change, and it may also expire.

- [Introduction](#introduction)
- [URLs for Named Routes](#urls-for-named-routes)
    - [Route Parameters](#route-parameters)
- [The Current URL](#the-current-url)
- [Signed URLs](#signed-urls)
    - [Validating Signed Route Requests](#validating-signed-route-requests)
    - [Ignoring Query Parameters](#ignoring-query-parameters)
    - [Responding to Invalid Signed Routes](#responding-to-invalid-signed-routes)

## Introduction

Athenna builds the URLs of your routes from their names, so a link never breaks when a path
changes. Inside a request, a URL has the protocol and the host of the request; outside of
one, as in a command or a job, it starts with the `APP_URL` of your `.env` file.

## URLs for Named Routes

Give a route a name with `name()`, and build its URL with `Route::url()`:

```rust standalone_crate
use athenna::prelude::*;

# fn main() -> Result<()> {
# Config::set("app.url", "https://example.com")?;
Route::get("/orders/:id", async |ctx: Context| ctx.response.send(())).name("orders.show");

let url = Route::url("orders.show", json!({ "id": 7 }))?;

assert_eq!(url, "https://example.com/orders/7");
# Ok(())
# }
```

When two routes have the same name, the last one wins. A name that no route has is an
`E_ROUTE_NOT_FOUND` error.

### Route Parameters

The parameters are a JSON object, or `()` for none. The names of the path fill it, and the
others go to the query, in their order. A list or an object of the query is written with
brackets, as the query of a request reads it back, and `null` is left out:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
# Config::set("app.url", "https://example.com")?;
Route::get("/orders/:id", async |ctx: Context| ctx.response.send(())).name("orders.show");

let url = Route::url("orders.show", json!({ "id": 7, "tab": "items", "tags": ["paid"] }))?;

assert_eq!(url, "https://example.com/orders/7?tab=items&tags%5B%5D=paid");
# Ok(())
# }
```

A parameter of the path that is missing is an `E_MISSING_PARAMETER` error, and a `*` takes the
rest of a path, as `docs/getting-started`.

## The Current URL

The request knows its own URL:

| Method | Example |
| --- | --- |
| `ctx.request.original_url()` | `/orders?page=2` |
| `ctx.request.original_host_url()` | `https://example.com/orders?page=2` |
| `ctx.request.base_url()` | `/orders` |
| `ctx.request.base_host_url()` | `https://example.com/orders` |
| `ctx.request.route_url()` | `/orders/:id`, the path of the route |
| `ctx.session.previous_url()` | The last page that the user saw, on a route with a [session](session.md). |

## Signed URLs

A signed URL has a signature of your `APP_KEY`, so it opens only as it was given, as the
unsubscribe link of a mail, which works without a login. Build one with
`Route::signed_url()`:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
# Config::set("app.url", "https://example.com")?;
Route::get("/unsubscribe/:user", async |ctx: Context| ctx.response.send("Unsubscribed"))
    .name("unsubscribe")
    .middleware("signed_url");

let url = Route::signed_url("unsubscribe", json!({ "user": 7 }))?;

assert!(url.starts_with("https://example.com/unsubscribe/7?signature="));
# Ok(())
# }
```

A link that should stop working after a while expires with `Route::temporary_signed_url()`:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
Route::get("/invoices/:id", async |ctx: Context| ctx.response.send(()))
    .name("invoices.download")
    .middleware("signed_url");

let url = Route::temporary_signed_url("invoices.download", 30.minutes(), json!({ "id": 42 }))?;

assert!(url.contains("?expires="));
# Ok(())
# }
```

A link to sign in should open only once. `Route::single_use_signed_url()` makes one, and the
same middleware refuses the second request with a 403 `E_USED_SIGNATURE`:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
Route::get("/sign-in/:user", async |ctx: Context| ctx.response.send(()))
    .name("sign-in")
    .middleware("signed_url");

let url = Route::single_use_signed_url("sign-in", 15.minutes(), json!({ "user": 7 }))?;
# Ok(())
# }
```

It needs the feature `cache`, whose default store keeps what was used. With more than one
server, use a store that they share, as `redis`. Any request counts as the use, also the one
of a mail service that opens the links to check them: for a mail, open a page with a button
that sends a `POST`.

The signature covers the path and the query, not the host, so a proxy that changes the
protocol does not break a link. A link signed on one host also opens on another host with
the same `APP_KEY`. When you [rotate your key](../../crypt/guide/encryption.md#rotating-the-key),
the keys of `APP_PREVIOUS_KEYS` still open the links that you already sent.

`signature`, `expires` and `once` are kept for the URL, so a parameter with one of these names is an
`E_RESERVED_PARAMETER` error.

### Validating Signed Route Requests

The `signed_url` middleware refuses a request whose URL changed, as you saw above. You may also
check it in a method, with `ctx.request.has_valid_signature()`, which is false for a URL that
opens once, as only the middleware marks it as used:

```rust
# use athenna::prelude::*;
async fn unsubscribe(ctx: Context) -> Result<Response> {
    if !ctx.request.has_valid_signature() {
        return Err(Exception::new("This link is not valid.").status(403));
    }

    ctx.response.send("Unsubscribed")
}
```

### Ignoring Query Parameters

Some services add parameters to the links that they show, as `utm_source`. You may let them
in on a route with `ValidateSignature::ignore()`, or on every route with the
`APP_SIGNED_URL_IGNORE` variable, as `utm_source,fbclid`:

```rust standalone_crate
# use athenna::prelude::*;
Route::get("/unsubscribe/:user", async |ctx: Context| ctx.response.send("Unsubscribed"))
    .name("unsubscribe")
    .middleware(ValidateSignature::ignore(["utm_source"]));
```

Nobody signed an ignored parameter, so never trust its value.

### Responding to Invalid Signed Routes

A URL that changed, or that has no signature, receives a 403 `E_INVALID_SIGNATURE`, and an
expired one a 403 `E_EXPIRED_SIGNATURE`. A second use of a URL that opens once is a 403
`E_USED_SIGNATURE`. Your handler of errors may answer them with a page
that offers a new link. Without an `APP_KEY`, the middleware answers 500, so the mistake
shows.
