# Cookies

> **TL;DR** Read with `ctx.request.cookie(name)` and send with `ctx.response.cookie()`.
> Every cookie is encrypted with your `APP_KEY`, so the browser can neither read it nor
> change it.

- [Introduction](#introduction)
- [Reading Cookies](#reading-cookies)
- [Sending Cookies](#sending-cookies)
    - [Cookie Attributes](#cookie-attributes)
    - [Deleting Cookies](#deleting-cookies)
- [Cookies and Encryption](#cookies-and-encryption)
    - [Excluding Cookies From Encryption](#excluding-cookies-from-encryption)
- [Testing](#testing)

## Introduction

Cookies are small values that the browser keeps and sends back with each request. Athenna
encrypts every cookie that your application sends with a key derived from the `APP_KEY` of
your `.env` file, so the browser can neither read them nor change them: a cookie that someone
changed reads as `None`, as one that was never sent.

## Reading Cookies

You may read a cookie of the request with `ctx.request.cookie(name)`, which gives it already
decrypted:

```rust
use athenna::prelude::*;

async fn show(ctx: Context) -> Result<Response> {
    let theme = ctx.request.cookie("theme").unwrap_or_else(|| "light".to_string());

    ctx.response.send(json!({ "theme": theme }))
}
```

`ctx.request.cookies()` gives every cookie that could be read as a JSON object, by name.

## Sending Cookies

You may send a cookie with `ctx.response.cookie()`. A pair of a name and a value is enough,
and `Cookie::new()` gives it more attributes:

```rust
# use athenna::prelude::*;
async fn update(ctx: Context) -> Result<Response> {
    ctx.response
        .cookie(("theme", "dark"))
        .cookie(Cookie::new("cookie_consent", "accepted").forever());

    ctx.response.send("Saved")
}
```

A cookie takes the place of a cookie of the same answer with the same name, path and domain.

### Cookie Attributes

What a cookie does not set comes from `http.cookies`: the path `/`, `HttpOnly`,
`SameSite=Lax`, and `Secure` when your `APP_URL` starts with `https://`. You may change them
for one cookie:

```rust
# use athenna::prelude::*;
let cookie = Cookie::new("tab", "orders")
    .max_age(30.minutes())
    .path("/admin")
    .domain("example.com")
    .secure(true)
    .http_only(false)
    .same_site(SameSite::Strict);
#
# assert_eq!(cookie.value(), "orders");
```

| Method | Description |
| --- | --- |
| `max_age(span)` | How long the browser keeps it. Without it, until the browser closes. |
| `expires(time)` | The moment it expires, as a `SystemTime`. |
| `forever()` | 400 days, the most that browsers keep a cookie. |
| `path(path)` | The paths that receive it. |
| `domain(domain)` | The domain that receives it, with its subdomains. |
| `secure(bool)` | Only over `https`. `SameSite::None` always has it. |
| `http_only(bool)` | Hidden from the JavaScript of the page. |
| `same_site(value)` | `SameSite::Lax`, `Strict` or `None`: whether other sites send it. |

The variables `SESSION_DOMAIN`, `SESSION_SECURE_COOKIE` and `SESSION_SAME_SITE` change the
defaults of every cookie.

A browser ignores a cookie of more than 4096 bytes, so Athenna never sends one: in debug
mode and in your tests, the request fails with a 500 that says which cookie it was, and
otherwise the cookie is left out and the log has a warning.

### Deleting Cookies

You may delete a cookie with `ctx.response.without_cookie()`. A cookie sent with a path or
a domain of its own is only deleted with the same ones:

```rust
# use athenna::prelude::*;
async fn dismiss(ctx: Context) -> Result<Response> {
    ctx.response
        .without_cookie("tour")
        .without_cookie(Cookie::new("tab", "").path("/admin"));

    ctx.response.send("Dismissed")
}
```

## Cookies and Encryption

Each cookie is encrypted with AES-256-GCM and bound to its name, so the value of one cookie
never passes for another, and lasts as long as the cookie. A cookie is only decrypted when
you read it, so an application without an `APP_KEY` fails only when it sends one.

When you [rotate your key](../../crypt/guide/encryption.md#rotating-the-key), the keys of
`APP_PREVIOUS_KEYS` still read the cookies that the browsers already have.

### Excluding Cookies From Encryption

A cookie that the JavaScript of your page, or another service, needs to read may be sent as
it is. List its name in `http.cookies.plain`, and Athenna reads and writes it without
encryption, only percent-encoded:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.cookies.plain", ["cookie_consent"])?;
# Ok(())
# }
```

## Testing

In your tests, each `TestRequest` keeps the cookies of its answers and sends them back, as
a browser does. You may send a cookie with `.cookie(name, value)`, as plain text, and check
the cookies of the answer with the asserts below:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
Route::get("/theme", async |ctx: Context| {
    let theme = ctx.request.cookie("theme").unwrap_or_default();

    ctx.response.cookie(("seen", "yes")).send(theme)
});

let response = TestRequest::new().get("/theme").cookie("theme", "dark").await;

response.assert_status_code(200).assert_cookie("seen", "yes");
assert_eq!(response.text(), "dark");
# }
```

| Method | Asserts |
| --- | --- |
| `assert_cookie(name, value)` | The answer sends the cookie with this value, decrypted. |
| `assert_cookie_expired(name)` | The answer deletes the cookie. |
| `assert_cookie_present(name)`, `assert_cookie_missing(name)` | The answer sends the cookie, or does not. |

`response.cookie(name)` gives the value of a cookie of the answer, decrypted.
