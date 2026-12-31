# Rate Limiting

> **TL;DR** Every client may already make 1000 requests a minute to your application. Give
> a route its own limit with `.rate_limit()`, and past it the answer is a 429 that says
> when to try again. Use `store` to share the counters among servers.

- [Introduction](#introduction)
- [Limiting Routes](#limiting-routes)
    - [Groups and Resources](#groups-and-resources)
    - [Routes Without a Limit](#routes-without-a-limit)
    - [Several Windows](#several-windows)
    - [Sharing Counters](#sharing-counters)
- [Who Is Counted](#who-is-counted)
    - [Counting by Something Else](#counting-by-something-else)
    - [One Counter for Every Client](#one-counter-for-every-client)
    - [Choosing a Limit for Each Request](#choosing-a-limit-for-each-request)
- [Responses](#responses)
    - [Clients That Insist](#clients-that-insist)
- [Letting Some Clients Pass](#letting-some-clients-pass)
- [Running Code on Each Request](#running-code-on-each-request)
- [When the Limit Counts](#when-the-limit-counts)
- [The Limit of Every Request](#the-limit-of-every-request)
    - [Changing It With Code](#changing-it-with-code)
    - [Turning Limits Off](#turning-limits-off)
- [Where the Counters Live](#where-the-counters-live)
- [Available Methods](#available-methods)
- [Testing](#testing)

## Introduction

A rate limit caps how many requests each client may make in a window of time, as 60
messages a minute. It keeps a client from trying password after password on your login, and
a busy script from slowing your application down for everybody else. Past the limit, the
request is answered with a `429 Too Many Requests`, and your method never runs.

Athenna limits every request from the start: each client may make 1000 requests a minute to
your application, and you may give a route a limit of its own:

```rust
use athenna::prelude::*;

Route::post("/messages", async |ctx: Context| ctx.response.status(201).send(json!({})))
    .rate_limit(RateLimit::per_minute(60));
```

Each window is fixed: it starts with the first request of the client, and its counter goes
back to zero when it ends.

## Limiting Routes

You may give a route a limit with `.rate_limit()`, and the route leaves the limit of
`http.rate_limit` that every other request has. `RateLimit` starts with one window:

| Method | Description |
| --- | --- |
| `RateLimit::per_second(max)` | `max` requests a second. |
| `RateLimit::per_minute(max)` | `max` requests a minute. |
| `RateLimit::per_hour(max)` | `max` requests an hour. |
| `RateLimit::per_day(max)` | `max` requests a day. |
| `RateLimit::per(max, span)` | `max` requests in each window of `span`, as `RateLimit::per(100, 5.minutes())`. |

### Groups and Resources

A group and a resource have `.rate_limit()` too, and each of their routes counts the
requests with it:

```rust
# use athenna::prelude::*;
Route::group(|| {
    Route::get("/api/orders", async |ctx: Context| ctx.response.send(json!([])));
    Route::get("/api/users", async |ctx: Context| ctx.response.send(json!([])));
})
.rate_limit(RateLimit::per_minute(120));
```

A route with a limit of its own inside such a group has both, and a request must have room
in each of them. They count in the order of the middlewares, the limits of the outer groups
first.

### Routes Without a Limit

`RateLimit::none()` takes a route out of every limit: the one of `http.rate_limit`, and the
ones of its groups. On a group, it does the same for each route of the group without a limit
of its own or of an inner group:

```rust
# use athenna::prelude::*;
Route::get("/health", async |ctx: Context| ctx.response.send("ok")).rate_limit(RateLimit::none());
```

### Several Windows

A single window is not always enough. An export may allow bursts of 10 a minute, but no
more than 100 a day. `.and()` adds the windows of another limit, and the request must have
room in every one of them:

```rust
# use athenna::prelude::*;
Route::post("/exports", async |ctx: Context| ctx.response.send(json!({})))
    .rate_limit(RateLimit::per_minute(10).and(RateLimit::per_day(100)));
```

Only the windows of the limit given to `.and()` are used, so give the other options to the
first one.

### Sharing Counters

The routes with the same limit share the counter of each client: a client that made 60
requests to a route with `RateLimit::per_minute(60)` has no room left on any other route with
`RateLimit::per_minute(60)`. You may give a limit a counter of its own with `.bucket()`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])))
    .rate_limit(RateLimit::per_minute(1));
Route::get("/users", async |ctx: Context| ctx.response.send(json!([])))
    .rate_limit(RateLimit::per_minute(1));
Route::get("/invoices", async |ctx: Context| ctx.response.send(json!([])))
    .rate_limit(RateLimit::per_minute(1).bucket("invoices"));

let request = TestRequest::new();

request.get("/orders").await.assert_status_code(200);
request.get("/users").await.assert_status_code(429);
request.get("/invoices").await.assert_status_code(200);
# }
```

## Who Is Counted

By default, a client is the address that the request came from, after your
[trusted proxies](server.md): behind a proxy that you do not trust, every client is the proxy,
and the whole application shares one counter. An IPv6 address counts with its whole `/64`
network, as a provider gives a whole network to one client, so changing addresses inside it
does not start the count again.

### Counting by Something Else

You may count by something else with `.by()`, as the user that a middleware found, so the
user has the same limit on every device. It takes a text, or an async closure that returns
the text of the request:

```rust
# use athenna::prelude::*;
Route::post("/notes", async |ctx: Context| ctx.response.status(201).send(json!({})))
    .middleware(async |ctx: Context| -> Result<()> {
        // Find the user of the request, as a middleware of authentication does.
        ctx.data.set("user_id", "7".to_string());

        Ok(())
    })
    .rate_limit(RateLimit::per_minute(60).by(async |ctx: Context| {
        ctx.data
            .get::<String>("user_id")
            .map_or_else(|_| ctx.request.ip(), |id| format!("user:{id}"))
    }));
```

A limit whose `.by()` is a closure counts as a middleware, after the middlewares given
before it, so the closure may read what they found. See [When the Limit Counts](#when-the-limit-counts).

### One Counter for Every Client

Some limits protect the whole application instead of each client, as 1000 sign ups a minute.
`.global()` gives every client one counter together. Give the limit a `.bucket()` too, so it
does not share its counter with other limits:

```rust
# use athenna::prelude::*;
Route::post("/signups", async |ctx: Context| ctx.response.status(201).send(json!({})))
    .rate_limit(RateLimit::per_minute(1_000).bucket("signups").global());
```

### Choosing a Limit for Each Request

When the limit depends on who calls, as a team whose plan allows more requests, you may
build a `RateLimit` in a middleware of your own and call its `handle()`, as `RateLimit` is a
middleware too:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::group(|| {
    Route::get("/api/projects", async |ctx: Context| ctx.response.send(json!([])));
})
# .middleware(async |ctx: Context| -> Result<()> {
#     if let Some(team) = ctx.request.header("x-team") {
#         ctx.data.set("team", team.to_string());
#     }
#
#     Ok(())
# })
.middleware(async |ctx: Context| -> Result<()> {
    // The team that a middleware of authentication found before.
    let limit = match ctx.data.get::<String>("team") {
        Ok(team) => RateLimit::per_minute(600).by(format!("team:{team}")),
        Err(_) => RateLimit::per_minute(10),
    };

    limit.handle(ctx).await
});

let request = TestRequest::new();

request
    .get("/api/projects")
    .header("x-team", "7")
    .await
    .assert_header_contains(json!({ "x-ratelimit-limit": "600" }));
request
    .get("/api/projects")
    .await
    .assert_header_contains(json!({ "x-ratelimit-limit": "10" }));
# }
```

A `RateLimit` given with `.middleware()`, or called by a middleware, is not a limit of the
route, so the route keeps the limit of `http.rate_limit` too.

## Responses

Each answer within the limit says how many requests the client has left, and an answer past
it is a 429 that says when to try again. With more than one limit, or more than one
window, the headers show the one with the fewest requests left:

| Header | Description |
| --- | --- |
| `X-RateLimit-Limit` | How many requests the window allows. |
| `X-RateLimit-Remaining` | How many are left in it. |
| `X-RateLimit-Reset` | In how many seconds the window ends. |
| `Retry-After` | Past the limit only: in how many seconds the client may try again. |

You may see them in a test:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::post("/messages", async |ctx: Context| ctx.response.status(201).send(json!({})))
    .rate_limit(RateLimit::per_minute(2));

let request = TestRequest::new();

request
    .post("/messages")
    .await
    .assert_status_code(201)
    .assert_header_contains(json!({
        "x-ratelimit-limit": "2",
        "x-ratelimit-remaining": "1",
        "x-ratelimit-reset": "60",
    }));
request.post("/messages").await.assert_status_code(201);
request
    .post("/messages")
    .await
    .assert_status_code(429)
    .assert_header_contains(json!({ "x-ratelimit-remaining": "0", "retry-after": "60" }))
    .assert_body_contains(json!({
        "code": "E_TOO_MANY_REQUESTS_ERROR",
        "message": "Rate limit exceeded, retry in 1 minute",
    }));
# }
```

The 429 is a `TooManyRequestsException`, which the handler of errors answers as any other
[HTTP error](errors.md). The answers that your method fails also keep the headers.

You may choose the headers in `http.rate_limit.add_headers_on_exceeding`, for the answers
within the limit, and in `http.rate_limit.add_headers`, for the ones past it. Each one is an
`HttpRateLimitHeaders` with `limit`, `remaining`, `reset` and `retry_after`, all on, and
`retry_after` is only sent past the limit. `http.rate_limit.enable_draft_spec` names them as the draft of the IETF,
`RateLimit-Limit`, `RateLimit-Remaining` and `RateLimit-Reset`:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.rate_limit.enable_draft_spec", true)?;
Config::set("http.rate_limit.add_headers_on_exceeding.reset", false)?;
# Ok(())
# }
```

### Clients That Insist

A client that keeps trying past the limit may deserve less patience. You may answer it with a
`403 Forbidden` after some requests past the limit with `.ban()`, and run a closure then
with `.on_ban_reach()`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::post("/login", async |ctx: Context| ctx.response.send(json!({})))
    .rate_limit(RateLimit::per_minute(1).ban(1));

let request = TestRequest::new();

request.post("/login").await.assert_status_code(200);
request.post("/login").await.assert_status_code(429);
request
    .post("/login")
    .await
    .assert_status_code(403)
    .assert_header_contains(json!({ "retry-after": "60" }))
    .assert_body_contains(json!({ "code": "E_FORBIDDEN_ERROR" }));
# }
```

`.ban(n)` answers the first `n` requests past the limit with a 429, and the next ones with
a 403, until the window ends. Two other options keep such a client out for longer:

| Method | Description |
| --- | --- |
| `continue_exceeding()` | Start the window again with each request past the limit, so the client must stop for a whole window. |
| `exponential_backoff()` | Double the wait with each request past the limit: one window, then two, four and so on, up to a year. |

With both, `continue_exceeding()` wins. The wait shows in `Retry-After`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::post("/login", async |ctx: Context| ctx.response.send(json!({})))
    .rate_limit(RateLimit::per_minute(1).exponential_backoff());

let request = TestRequest::new();

request.post("/login").await.assert_status_code(200);

for wait in ["60", "120", "240"] {
    request
        .post("/login")
        .await
        .assert_status_code(429)
        .assert_header_contains(json!({ "retry-after": wait }));
}
# }
```

## Letting Some Clients Pass

Some clients should never be limited, as your own servers or a monitor. You may list them in
`http.rate_limit.allow_list`, as addresses, networks, or what a `.by()` gives:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.rate_limit.allow_list", ["10.0.0.0/8", "203.0.113.7", "team:1"])?;
# Ok(())
# }
```

An address or a network only matches the address of the client, so a client never passes
for one of them through what its `.by()` returns. The other entries match what `.by()`
returns.

For anything else, `.allow()` takes an async closure that lets the request pass. As a
closure of `.by()`, it makes the limit count as a middleware:

```rust
# use athenna::prelude::*;
Route::get("/status", async |ctx: Context| ctx.response.send("ok")).rate_limit(
    RateLimit::per_minute(60).allow(async |ctx: Context| {
        ctx.request.header("user-agent").is_some_and(|agent| agent.starts_with("Monitor/"))
    }),
);
```

A request that passes is not counted, and its answer has no header of that limit.

## Running Code on Each Request

You may run an async closure as the limit counts, as to write a log or to warn your team.
Each one receives the context of the request and who the limit counts, as `203.0.113.7` or
what `.by()` returned:

```rust
# use athenna::prelude::*;
Route::post("/login", async |ctx: Context| ctx.response.send(json!({}))).rate_limit(
    RateLimit::per_minute(5)
        .ban(20)
        .on_exceeded(async |_: Context, key: String| {
            Log::warn(format!("{key} passed the limit of the login"));
        })
        .on_ban_reach(async |_: Context, key: String| {
            Log::warn(format!("{key} was banned from the login"));
        }),
);
```

| Method | Runs |
| --- | --- |
| `on_exceeding(closure)` | In each request, once for each window of the limit that still has room, even when a later window refuses it. |
| `on_exceeded(closure)` | In each request past the limit, before its 429 or 403. |
| `on_ban_reach(closure)` | In each request that `ban` answers with a 403, after `on_exceeded`. |

## When the Limit Counts

A request past the limit should cost your application as little as possible, so Athenna
counts it as early as it can:

- The limit of `http.rate_limit` counts the request before the global middlewares and before
  its body is read. It counts the URLs without a route too, and the files of
  `http.static_files`.
- The limit of a route, of a group or of a resource counts before the body is read and before
  every middleware, so a client past it never sends a form with files to your disk.
- A limit whose `.by()` or `.allow()` is a closure counts as a middleware instead, after the
  body is read and after the middlewares given before it, as the closure may read them. A
  closure of `.by()` or `.allow()` given to [`Server::rate_limit()`](#changing-it-with-code)
  makes the limits of the routes count so too.
- A preflight of [CORS](security-headers.md#preflight-requests) never counts.

A closure that runs before the body may take at most `http.timeout`, or the request answers
a 503, as a slow method does.

## The Limit of Every Request

The limit of every request lives in `http.rate_limit`, the struct `HttpRateLimit`. Its
options are also the defaults of the limits of your routes, for what they do not set:

| Option | Default | Description |
| --- | --- | --- |
| `enabled` | `true` | Limit the requests. With `false`, no limit counts, the ones of the routes neither. |
| `global` | `true` | Limit every route without a limit of its own, and the URLs without a route. |
| `max` | `1000` | How many requests a client may make in each window. |
| `time_window` | 1 minute | How long a window lasts. |
| `ban` | none | Answer with a 403 after this many requests past the limit. |
| `allow_list` | none | The clients out of every limit. |
| `continue_exceeding` | `false` | Start the window again with each request past the limit. |
| `exponential_backoff` | `false` | Double the wait with each request past the limit. |
| `store` | none | The store of the cache that keeps the counters. |
| `cache` | `5000` | How many counters the memory keeps, when there is no `store`. |
| `skip_on_error` | `false` | Let the request pass when the store of the counters fails. |
| `enable_draft_spec` | `false` | Name the headers `RateLimit-*` instead of `X-RateLimit-*`. |
| `add_headers` | all on | The headers of an answer past the limit. |
| `add_headers_on_exceeding` | all on | The headers of an answer within the limit. |

You may change them with `Config::set()`:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.rate_limit.max", 300)?;
Config::set("http.rate_limit.time_window", 1.minutes())?;
Config::set("http.rate_limit.ban", 100)?;
# Ok(())
# }
```

### Changing It With Code

A configuration cannot hold a closure. `Server::rate_limit()` changes the limit of every
request with a `RateLimit`, as to count by the key of an API, and what it does not set still
comes from `http.rate_limit`. The limits of your routes take from it what they do not set
too, as its `.by()` and its closures:

```rust standalone_crate
# use athenna::prelude::*;
Server::rate_limit(
    RateLimit::per_minute(300)
        .by(async |ctx: Context| {
            ctx.request.header("x-api-key").map_or_else(|| ctx.request.ip(), ToString::to_string)
        })
        .on_exceeded(async |_: Context, key: String| {
            Log::warn(format!("{key} passed the limit"));
        }),
);
```

For the routes without a limit of their own, its closures run before the body is read, so
they cannot read it.

### Turning Limits Off

| To turn off | Use |
| --- | --- |
| Every limit, the ones of the routes too | `http.rate_limit.enabled` set to `false` |
| The limit of the routes without one of their own | `http.rate_limit.global` set to `false`, or `Server::rate_limit(RateLimit::none())` |
| The limits of a route or of a group | `.rate_limit(RateLimit::none())` |

## Where the Counters Live

By default, the counters live in the memory of the process, at most `http.rate_limit.cache`
of them, and the ones used least recently leave first. That is enough for one server, but
each server of your application would count on its own. With `store`, the counters live in a
store of the [cache](../../cache/guide/cache.md), as Redis, and every server shares them. It
needs the feature `cache` of Athenna, and `redis` for Redis:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.rate_limit.store", "redis")?;
# Ok(())
# }
```

A limit may choose its own store with `.store()`, as `RateLimit::per_minute(60).store("redis")`.
Redis counts each request with one script, so parallel requests of many servers never pass
the limit.

When the store fails, as Redis down, the request fails with a 500. With `skip_on_error`, the
request passes instead, without counting and without the headers of the limit. A store
that does not exist, or that is off, always fails, as it would never limit anything.

## Available Methods

| Method | Description |
| --- | --- |
| `per_second(max)`, `per_minute(max)`, `per_hour(max)`, `per_day(max)`, `per(max, span)` | The window of the limit. |
| `none()` | No limit, for a route or a group. |
| `and(limit)` | Another window that the request must also respect. |
| `by(key)` | Count by a text or an async closure instead of the address of the client. |
| `bucket(name)` | A counter of its own, apart from the other limits with the same windows. |
| `global()` | One counter for every client together. |
| `ban(requests)` | A 403 instead of a 429 after this many requests past the limit. |
| `allow(closure)` | Leave out the requests that the closure allows. |
| `continue_exceeding()` | Start the window again with each request past the limit. |
| `exponential_backoff()` | Double the wait with each request past the limit. |
| `store(name)` | Keep the counters in a store of the cache. |
| `skip_on_error()` | Let the request pass when the store fails. |
| `on_exceeding(closure)`, `on_exceeded(closure)`, `on_ban_reach(closure)` | Run code as the limit counts. |

`.by()` takes anything that implements `IntoRateLimitKey`: a `&str`, a `String`, or an async
closure `async |ctx: Context| -> String`.

## Testing

In your tests, `TestRequest` comes from `127.0.0.1`, and you may send a request from another
client with `.remote_address()`:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])))
    .rate_limit(RateLimit::per_minute(1));

let request = TestRequest::new();

request.get("/orders").await.assert_status_code(200);
request.get("/orders").await.assert_status_code(429);
request.get("/orders").remote_address("203.0.113.7").await.assert_status_code(200);
# }
```

When your application keeps the counters in Redis, your tests may keep them in the memory of
the cache instead, with no Redis running:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Config::set("http.rate_limit.store", "redis")?;
Config::set("cache.stores.redis", StoreConfig::memory())?;
Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])))
    .rate_limit(RateLimit::per_minute(1));

let request = TestRequest::new();

request.get("/orders").await.assert_status_code(200);
request.get("/orders").await.assert_status_code(429);
# Ok(())
# }
```

To test without any limit, set `http.rate_limit.enabled` to `false`.
