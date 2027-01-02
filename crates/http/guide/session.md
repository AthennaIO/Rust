# HTTP Session

> **TL;DR** Add the `session` middleware and use `ctx.session` to keep values between the
> requests of one user. When a form fails its validation, Athenna sends the user back with
> the errors and what they typed.

- [Introduction](#introduction)
    - [Configuration](#configuration)
    - [Session Stores](#session-stores)
- [Interacting With the Session](#interacting-with-the-session)
    - [Retrieving Data](#retrieving-data)
    - [Storing Data](#storing-data)
    - [Flash Data](#flash-data)
    - [Deleting Data](#deleting-data)
    - [Regenerating the Session ID](#regenerating-the-session-id)
- [Validation Errors and Old Input](#validation-errors-and-old-input)
    - [Redirecting Back](#redirecting-back)
    - [Fields That Never Go Back](#fields-that-never-go-back)
- [Session Stores of Your Own](#session-stores-of-your-own)
- [Testing](#testing)

## Introduction

HTTP is stateless, so a session keeps what your application knows about a user from one
request to the next, as the items of a cart or a message to show on the next page.

A route has a session when it has the `session` middleware, which loads the session before
your method runs and saves it after, also when your method fails:

```rust
use athenna::prelude::*;

Route::group(|| {
    Route::get("/cart", async |ctx: Context| {
        let items: Vec<u64> = ctx.session.get("cart")?.unwrap_or_default();

        ctx.response.send(json!({ "items": items }))
    });
})
.middleware("session");
```

To give every route a session, add `StartSession` to the middlewares of the server with
`Server::middleware(StartSession)`. A session starts once in a request, even when the
middleware runs twice.

### Configuration

The session reads `http.session`, whose values come from your `.env` file:

| Variable | Default | Description |
| --- | --- | --- |
| `SESSION_DRIVER` | `cookie` | Where the sessions live: `cookie`, `memory`, `file`, `cache` or a store of your own. |
| `SESSION_LIFETIME` | `120` | The minutes that a session lasts after its last request. |
| `SESSION_EXPIRE_ON_CLOSE` | `false` | End the session when the browser closes. |
| `SESSION_ENCRYPT` | `false` | Encrypt what the stores of the server keep. |
| `SESSION_COOKIE` | `athenna_session` | The name of the cookie, by default the name of your application with `_session`. |
| `SESSION_STORE` | | The store of `cache` that the driver `cache` uses. |

### Session Stores

| Driver | Description |
| --- | --- |
| `cookie` | The session lives in its cookie, encrypted, so the server keeps nothing. A cookie has at most 4096 bytes, so keep it small. |
| `memory` | In the memory of the process, at most 100 000 sessions. For one server and your tests. |
| `file` | A file for each session in `storage/framework/sessions`, that only the user of the process reads. |
| `cache` | A store of [`cache`](../../cache/guide/cache.md), as Redis, chosen by `SESSION_STORE`. |

The stores of the server keep only a random id of 40 letters and digits in the cookie.
`memory`, `file` and the stores of your own lose their old sessions in a task of their own,
on 2 requests in 100, as `http.session.lottery` says.

With `cookie`, which keeps nothing on the server, a copy of an old cookie works until it
expires, so logging a user out of every device needs a store of the server.

## Interacting With the Session

The session is `ctx.session`. Each of its methods returns a `Result`: on a route without
the `session` middleware, it is a 500 that says how to give the route one.

### Retrieving Data

You may read a value with `get`, as the type that you need. A value that is missing, or of
another type, is `None`. Dots read a value inside another:

```rust
# use athenna::prelude::*;
async fn show(ctx: Context) -> Result<Response> {
    let locale: String = ctx.session.get("settings.locale")?.unwrap_or_else(|| "en".into());

    ctx.response.send(json!({ "locale": locale }))
}
```

| Method | Description |
| --- | --- |
| `get::<T>(key)` | The value, as a type. |
| `pull::<T>(key)` | The value, removing it from the session. |
| `has(key)` | Tells if the value is there and is not `null`. |
| `exists(key)` | Tells if the value is there, even `null`. |
| `all()` | Every value, as a JSON object. |
| `id()`, `token()` | The id of the session, and its token of [CSRF](csrf.md). |
| `previous_url()` | The last page that the user saw: a `GET` that answered below 400, not of a script nor a prefetch, and that did not go back itself. |

### Storing Data

You may keep any value that `serde` writes with `put`:

```rust
# use athenna::prelude::*;
async fn update(ctx: Context) -> Result<Response> {
    ctx.session.put("settings.locale", "pt-BR")?;

    ctx.response.send("Saved")
}
```

### Flash Data

A flashed value lasts until the end of the next request, as a message after a redirect:

```rust
# use athenna::prelude::*;
async fn store(ctx: Context) -> Result<Response> {
    ctx.session.flash("status", "Order placed!")?;

    ctx.response.redirect_to("/orders")
}
```

`now(key, value)` flashes a value for this request only, `reflash()` keeps every flashed value
for one more request, and `keep(["status"])` keeps only some.

### Deleting Data

`forget(key)` removes one value and `flush()` removes all of them, but the token of CSRF.
`flush()` also closes the [channels](../../websocket/guide/channels.md#taking-someone-out) of
the browser, which connects again by itself.

### Regenerating the Session ID

When a user logs in, give the session a new id with `regenerate()`, so an id that someone
else knew before the login opens nothing:

```rust
# use athenna::prelude::*;
async fn login(ctx: Context) -> Result<Response> {
    // Check the email and the password first.
    ctx.session.regenerate()?;
    ctx.session.put("user_id", 7)?;

    ctx.response.redirect_to("/dashboard")
}
```

`regenerate()` also gives a new token of CSRF, and the old id is destroyed at the end of the
request. When a user logs out, `invalidate()` does the same and removes every value. It closes
the [channels](../../websocket/guide/channels.md#taking-someone-out) of the browser too.
`regenerate_token()` changes only the token.

## Validation Errors and Old Input

When a form of a page fails its [validation](../../validator/guide/validation.md), on a route
with a session, Athenna sends the user back to the page, with the errors of each field and
what the user typed, so the form shows them again. Your method only runs with a valid form:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
struct SignUp {
    #[validate(email)]
    email: String,
    #[validate(min_length(12))]
    password: Password,
}

async fn store(ctx: Context) -> Result<Response> {
    let form = SignUp::validate(ctx.request.body().clone()).await?;

    ctx.session.flash("status", format!("Welcome, {}!", form.email))?;

    ctx.response.redirect_to("/dashboard")
}
```

A `RouteSchema` does the same before your method runs. A client that asks for JSON, with an
`Accept` of JSON or as a script with `X-Requested-With: XMLHttpRequest`, receives the 422
with the errors in JSON instead, and so does a route without a session, where the errors
have nowhere to go. `ctx.request.expects_json()` tells them apart.

On the next page, a view receives `errors`, the messages of each field, and `old`, what the
user typed:

```html
<form method="POST" action="/sign-up">
  {{{ csrf_field }}}
  <input name="email" value="{{ old.email ?? '' }}">
  @if(errors.email)
  <p class="error">{{ errors.email[0] }}</p>
  @end
</form>
```

In a method, `ctx.request.old::<T>(key)` reads what the user typed, with dots for a field
inside another:

```rust
# use athenna::prelude::*;
async fn create(ctx: Context) -> Result<Response> {
    let email: String = ctx.request.old("email")?.unwrap_or_default();

    ctx.response.send(json!({ "email": email }))
}
```

### Redirecting Back

The user goes back to the page of the `Referer` of the request, or else to the last page
that the session saw, or else to `/`. A `Referer` of another site is never followed, so
nobody can send your users away from your application. A `GET` never goes back to itself,
as it would fail again: it receives the 422. A form of `GET`, as a search, goes back with its
query as the old input. A request that went back is never the page to go back to, so two
pages never send the user to each other.

You may go back the same way in a method with `ctx.response.redirect_back()`:

```rust
# use athenna::prelude::*;
async fn subscribe(ctx: Context) -> Result<Response> {
    ctx.session.flash("status", "Subscribed!")?;

    ctx.response.redirect_back()
}
```

A handler of errors of your own goes back too when it falls back to the one of Athenna, with
`HttpExceptionHandler.handle(ctx).await`.

### Fields That Never Go Back

A password never goes back to the form, so the user types it again: a field whose name has
`password`, as `password_confirmation` and `current_password`, and a field of the type
`Password` in the body of a `RouteSchema`, whatever its name. Files and the `_token` field
never go back either.

To keep other fields out of the session, list them in `http.session.dont_flash`, with dots for
a field inside another and `*` for any item of a list:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.session.dont_flash", ["ssn", "card.number", "cards.*.cvc"])?;
# Ok(())
# }
```

A `Password` that your method validates with `T::validate()` is only known by its name, so
list it there when its name has no `password`.

With the `cookie` driver, what the user typed may not fit in the cookie: it goes away, and
the errors stay.

## Session Stores of Your Own

You may keep the sessions anywhere with a `SessionStore`, named with `Server::session_store()`
and chosen by `SESSION_DRIVER`. It keeps a text under the id of each session:

```rust standalone_crate
# use athenna::prelude::*;
use athenna::http::{Identity, SessionStore, Write};

/// Keeps the sessions in the store `sessions` of the cache.
struct CacheSessions;

impl SessionStore for CacheSessions {
    async fn read(&self, id: &str, _lifetime: Duration) -> Result<Option<String>> {
        Ok(Cache::store("sessions")?.get(&format!("session:{id}")).await?)
    }

    async fn write(
        &self,
        id: &str,
        payload: String,
        lifetime: Duration,
        _identity: &Identity,
        write: Write,
    ) -> Result<()> {
        let store = Cache::store("sessions")?;
        let key = format!("session:{id}");

        // A session destroyed during the request, as by a logout in another tab, stays so.
        if write == Write::Existing && !store.has(&key).await? {
            return Ok(());
        }

        Ok(store.set(&key, payload).ttl(lifetime).await?)
    }

    async fn destroy(&self, id: &str) -> Result<()> {
        Ok(Cache::store("sessions")?.delete(&format!("session:{id}")).await?)
    }
}

# fn main() -> Result<()> {
Server::session_store("cache_sessions", CacheSessions);
Config::set("http.session.driver", "cache_sessions")?;
# Ok(())
# }
```

`Identity` has the address and the browser of the user, for a store that lists the devices of
a user. A store whose keys do not expire alone deletes the old sessions in
`collect_garbage(lifetime)`.

## Testing

You may put values in the session before a request with `.with_session()`, and check the
session after it, flashed values too:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
Route::post("/checkout", async |ctx: Context| {
    let coupon: Option<String> = ctx.session.pull("coupon")?;

    ctx.session.flash("status", format!("Paid with {}", coupon.unwrap_or_default()))?;
    ctx.response.redirect_to("/orders")
})
.middleware("session");

TestRequest::new()
    .post("/checkout")
    .with_session(json!({ "coupon": "WELCOME10" }))
    .await
    .assert_redirect_to("/orders")
    .assert_session_has("status", "Paid with WELCOME10")
    .assert_session_missing("coupon");
# }
```

To test a form, tell the request the page it comes from with `.from()`, and check that it goes
back with its errors:

```rust standalone_crate
# use athenna::prelude::*;
# #[derive(Debug, Validate)]
# struct SignUp {
#     #[validate(email)]
#     email: String,
#     #[validate(min_length(12))]
#     password: Password,
# }
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
Route::post("/sign-up", async |ctx: Context| {
    SignUp::validate(ctx.request.body().clone()).await?;

    ctx.response.redirect_to("/dashboard")
})
.middleware("session");

TestRequest::new()
    .post("/sign-up")
    .from("/sign-up")
    .field("email", "ana")
    .field("password", "a secret")
    .await
    .assert_redirect_back_with_errors(&["email", "password"])
    .assert_session_has_input("email", "ana")
    .assert_session_missing_input("password");
# }
```

`.follow_redirects()` follows the redirects inside your application with a `GET` and the
cookies, as a browser, so you may check the page that the user sees at the end.

| Method | Asserts |
| --- | --- |
| `assert_session_has(key, value)` | The session has the value. |
| `assert_session_present(key)`, `assert_session_missing(key)` | The session has the key, or does not. |
| `assert_session_where(key, check)` | A closure accepts the value, as a type. |
| `assert_redirect_to(url)` | The answer redirects to the URL. |
| `assert_redirect_back()` | The answer redirects to the page of `.from()`. |
| `assert_redirect_back_with_errors(&[..])` | It goes back with errors of these fields. |
| `assert_redirect_back_without_errors()` | It goes back without errors. |
| `assert_session_has_input(key, value)`, `assert_session_missing_input(key)` | What the user typed goes back to the form, or does not. |
