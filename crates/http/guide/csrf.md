# CSRF Protection

> **TL;DR** Add the `csrf` middleware after `session`, and requests that other sites forge
> are refused. Forms and scripts of your own pages pass by themselves in modern browsers,
> and webhooks go in `except`.

- [Introduction](#introduction)
- [How Athenna Protects Your Application](#how-athenna-protects-your-application)
- [Sending the Token](#sending-the-token)
    - [Forms](#forms)
    - [JavaScript](#javascript)
- [Excluding URIs From Protection](#excluding-uris-from-protection)
- [Accepting Requests From Subdomains](#accepting-requests-from-subdomains)
- [Testing](#testing)

## Introduction

A cross-site request forgery is a page of another site that makes the browser of your user
send a request to your application, with the cookies of the user. Without protection, a form
of `evil.example.org` could change the email of a user who is logged in to your
application:

```html
<form action="https://example.com/user/email" method="POST">
  <input type="email" name="email" value="someone@evil.example.org">
</form>

<script>
  document.forms[0].submit();
</script>
```

The `csrf` middleware refuses these requests. It needs the [session](session.md), so it comes
after the `session` middleware:

```rust
use athenna::prelude::*;

Route::group(|| {
    Route::post("/user/email", async |ctx: Context| ctx.response.send("Changed"));
})
.middleware("session")
.middleware("csrf");
```

The middleware is `PreventRequestForgery`, so you may also give it to every route with
`Server::middleware(PreventRequestForgery::new())`, after `StartSession`.

## How Athenna Protects Your Application

The requests that only read, `GET`, `HEAD` and `OPTIONS`, always pass. For the others:

1. A request with `Sec-Fetch-Site: same-origin` passes. Modern browsers send this header
   themselves, and no page can change it, so the forms and the scripts of your own pages
   need nothing else.
2. Any other request needs the token of the session, compared in constant time. A browser
   that does not send `Sec-Fetch-Site` needs it too.

A request without a valid token receives a 403 `E_TOKEN_MISMATCH`, with the header
`X-CSRF-Error: token-mismatch`.

## Sending the Token

### Forms

On a route with a session, the views of `ctx.response.view()` receive `csrf_field`, a hidden
field with the token. Write it with three braces, as it is HTML:

```html
<form method="POST" action="/user/email">
  {{{ csrf_field }}}
  <input type="email" name="email">
</form>
```

The field is `_token`. It is read from the body as it came, so a `RouteSchema` does not need
it, and never receives it.

### JavaScript

A script may send the token in the `X-CSRF-TOKEN` header. Views also receive `csrf_token`,
the token alone, to write in a tag of the page:

```html
<meta name="csrf-token" content="{{ csrf_token }}">
```

After each request, the middleware also gives the cookie `XSRF-TOKEN`, encrypted and readable
by your scripts. Libraries such as Axios send it back in the `X-XSRF-TOKEN` header by
themselves.

## Excluding URIs From Protection

Some requests never come from your pages, as the webhooks of a payment service. You may
leave their paths out with `except`, where `*` is any text:

```rust standalone_crate
# use athenna::prelude::*;
Server::middleware(StartSession);
Server::middleware(PreventRequestForgery::new().except(["/webhooks/*"]));
```

## Accepting Requests From Subdomains

A request of a subdomain of your site, as `app.example.com` for `example.com`, sends
`Sec-Fetch-Site: same-site`. It needs the token, unless you trust your subdomains with
`allow_same_site()`:

```rust standalone_crate
# use athenna::prelude::*;
Server::middleware(StartSession);
Server::middleware(PreventRequestForgery::new().allow_same_site());
```

## Testing

`TestRequest` sends `Sec-Fetch-Site: same-origin`, as a page of your application, so your
tests need no token. To test a request of another site, send `cross-site`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
Route::post("/user/email", async |ctx: Context| ctx.response.send("Changed"))
    .middleware("session")
    .middleware("csrf");

TestRequest::new()
    .post("/user/email")
    .header("Sec-Fetch-Site", "cross-site")
    .await
    .assert_status_code(403)
    .assert_body_contains(json!({ "code": "E_TOKEN_MISMATCH" }));
# }
```
