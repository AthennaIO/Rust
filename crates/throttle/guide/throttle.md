# Throttle

> **TL;DR** A throttle keeps your calls to an API under its limits: it holds each call
> until there is room and runs them in order. Say the rules, wrap the call in
> `schedule()`, and servers that share the cache share the limit too.

- [Introduction](#introduction)
- [Defining Rules](#defining-rules)
- [Running Calls](#running-calls)
    - [Concurrency](#concurrency)
    - [Timeout](#timeout)
    - [Cancelling a Call](#cancelling-a-call)
- [Targets](#targets)
    - [Choosing a Target](#choosing-a-target)
- [Retrying Failed Calls](#retrying-failed-calls)
- [Following the Headers of an API](#following-the-headers-of-an-api)
- [Watching the Queue](#watching-the-queue)
- [Where the Counters Live](#where-the-counters-live)
    - [Choosing a Store](#choosing-a-store)
    - [Many Servers](#many-servers)
- [Clearing the Counters](#clearing-the-counters)
- [Errors](#errors)
- [Testing](#testing)

## Introduction

Most APIs limit how many calls you may send them: 10 in a second, 600 in a minute, 200 000
in a month. A call over the limit fails, and an API may block a key that keeps going over
it. A throttle runs your calls in the order they arrive, and holds each one until the rules
of the API have room for it, so your application never goes over a limit:

```rust
use athenna::prelude::*;

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let throttle = Throttle::build("guide:throttle:intro")
    .add_rule(Rule::per_second(10))
    .add_rule(Rule::per_month(200_000));

let name = throttle
    .schedule(async |_| {
        // Call the API here...
        Ok("Ana")
    })
    .await?;

assert_eq!(name, "Ana");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The key of the throttle names its counters in the cache, so every throttle with the same key
shares them, even on other servers. Keep it the same between deploys: a new key starts from
zero.

## Defining Rules

A rule is a limit per window. A call waits until every rule has room for it, up to its
[timeout](#timeout):

| Rule | The limit |
| --- | --- |
| `Rule::per_second(10)` | 10 calls in any second |
| `Rule::per_minute(600)` | 600 calls in any minute |
| `Rule::per_hour(5_000)` | 5 000 calls in any hour |
| `Rule::per_day(100_000)` | 100 000 calls in any day |
| `Rule::per_month(200_000)` | 200 000 calls in any 30 days |

The windows slide: a rule per minute counts the calls of the last 60 seconds, whenever you
ask, and not the calls since the minute on the clock started. A throttle without rules
fails with `ThrottleError::MissingRule`.

You may add the rules one by one with `add_rule()`, or many at once with `set_rules()`:

```rust
# use athenna::prelude::*;
let throttle = Throttle::build("example_api")
    .set_rules([Rule::per_second(10), Rule::per_minute(600)]);
```

## Running Calls

`schedule()` receives an async function that calls the API, and returns what it returns.
The function may use the values around it, and `?` turns any error into an `Exception`:

```rust
# use athenna::prelude::*;
# async fn fetch_name(_url: &str) -> Result<String> { Ok("Ana".into()) }
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let url = String::from("https://api.example.com/users/7");
let throttle = Throttle::build("guide:throttle:schedule").add_rule(Rule::per_second(10));

let name = throttle
    .schedule(async |_| {
        let name = fetch_name(&url).await?;

        Ok(name.to_uppercase())
    })
    .await?;

assert_eq!(name, "ANA");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

Write it as `async |target| { ... }`. The function runs again when a call is retried, so
it borrows the values around it, and `|target| async move { ... }` would move them into the
first call.

### Concurrency

By default, a throttle runs one call at a time, and the others wait in its queue. You may
let more calls run together with `max_concurrent()`. The clones of a throttle share its
queue, so clone it to use it from many tasks:

```rust
# use athenna::prelude::*;
let throttle = Throttle::build("example_api")
    .add_rule(Rule::per_second(10))
    .max_concurrent(5);
```

When many servers wait for the same window, they would all call the API at the same
millisecond. `jitter()` adds a random delay, up to the time you give, to each wait:

```rust
# use athenna::prelude::*;
let throttle = Throttle::build("example_api")
    .add_rule(Rule::per_second(10))
    .jitter(250.milliseconds());
```

### Timeout

A call waits at most 5 minutes before its function runs: for its turn, for the rules and
for the lock of the counters. When the rules need longer, the call does not wait for
nothing: it fails at once with `ThrottleError::Timeout`, and it is not counted. You may
change the timeout of a throttle with `timeout()`:

```rust
# use athenna::prelude::*;
let throttle = Throttle::build("example_api")
    .add_rule(Rule::per_minute(600))
    .timeout(30.seconds());
```

The throttles without `timeout()` use the `throttle` section of the configuration,
`ThrottleConfig`. `THROTTLE_TIMEOUT` sets it in seconds, or you may return the section from
a `#[config]` function:

```rust standalone_crate
# use athenna::prelude::*;
#[config]
fn throttle() -> ThrottleConfig {
    ThrottleConfig {
        timeout: 1.minutes(),
    }
}
#
# assert_eq!(Config::get::<ThrottleConfig>().timeout, 1.minutes());
```

A rule per day or per month may hold a call for hours, so give its throttle a longer
timeout, or `Duration::MAX` to wait as long as the rules need. Each retry waits again at most the timeout, and a retry that cannot run in time
returns the error of the function, as the one that the API answered.

The timeout only counts the wait: the function itself runs for as long as it needs. To stop
a call that takes too long, cancel it.

### Cancelling a Call

Drop the future of `schedule()` to cancel its call. A call that waits leaves the queue, and
one that runs stops at its next `.await`. The easiest way is a `Timeout`:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let throttle = Throttle::build("guide:throttle:timeout").add_rule(Rule::per_second(10));

let name = Timeout::when(throttle.schedule(async |_| Ok("Ana")))
    .after(30.seconds())
    .race()
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A call that is never awaited never runs, and never counts.

## Targets

An API may give you more than one key, each with limits of its own, or the same answer may
come from more than one service. Each of them is a target. A throttle keeps the counters of
each target apart, and gives each call one that has room for it. The metadata of a target
is what the call needs from it, as its key:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let throttle = Throttle::build("guide:throttle:targets")
    .add_rule(Rule::per_second(10))
    .add_target(Target::new("first").with_metadata("first-key"))
    .add_target(Target::new("second").with_metadata("second-key"));

let used = throttle
    .schedule(async |target| {
        let key = target.metadata();

        // Call the API with the key...
        Ok(key.to_string())
    })
    .await?;

assert_eq!(used, "first-key");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The id of a target names its counters, as `{key}:{id}`, so keep it the same between deploys.
The metadata never shows in logs nor in errors. All the targets of a throttle have the same
type of metadata, or `schedule()` fails with `ThrottleError::MixedMetadata`: an enum may
hold different services.

A target uses the rules of the throttle, unless it has rules of its own:

```rust
# use athenna::prelude::*;
let throttle = Throttle::build("example_api")
    .add_rule(Rule::per_second(10))
    .add_target(Target::new("free").with_metadata("free-key"))
    .add_target(
        Target::new("paid")
            .with_metadata("paid-key")
            .add_rule(Rule::per_second(100)),
    );
```

### Choosing a Target

`target_selection_strategy()` chooses the order in which a throttle tries the targets:

| Selection | The order |
| --- | --- |
| `Selection::FirstAvailable` | The first target with room, in the order they were added. The default |
| `Selection::RoundRobin` | The next target after the last one used. Each throttle starts at a random one |

When no target has room, the call waits for the first one that will, up to its timeout.

## Retrying Failed Calls

By default, the error of a call comes back at once. `retry_strategy()` receives a function
that decides what to do after each failure, with a `Decision`:

| Decision | What happens |
| --- | --- |
| `Decision::fail()` | The error comes back |
| `Decision::retry_same()` | The call runs again on the same target |
| `Decision::retry_other()` | The call runs again on another target, or on the same one when there is only one |
| `.cooldown(1.minutes())` | Added to any of them: the target receives no call for that time, on every server |

The function receives the error, the number of the attempt, the key and the id of the
target, and the ids of every target. The error is an `Exception`, and `error.original()`
gives back the error of your own type that `?` turned into it:

```rust
# use athenna::prelude::*;
#[derive(Debug, Error)]
#[error("the API answered {status}")]
struct ApiError {
    status: u16,
}

let throttle = Throttle::build("example_api")
    .add_rule(Rule::per_second(10))
    .add_target(Target::new("first").with_metadata("first-key"))
    .add_target(Target::new("second").with_metadata("second-key"))
    .retry_strategy(|retry| {
        let status = retry.error.original::<ApiError>().map(|error| error.status);

        match status {
            Some(429) => Decision::retry_other().cooldown(1.minutes()),
            Some(500..) if retry.attempt < 3 => Decision::retry_same(),
            _ => Decision::fail(),
        }
    });
```

Each new attempt waits for the rules again.

## Following the Headers of an API

Your counters and the ones of the API may disagree: another application may use the same
key, or the API may count in a different way. Most APIs send their counters in the headers
of each answer, as `x-ratelimit-remaining` and `x-ratelimit-reset`. Copy them into the
target with `sync_state()`, which changes both in one step:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let throttle = Throttle::build("guide:throttle:headers").add_rule(Rule::per_minute(600));

throttle
    .schedule(async |target| {
        // The API answered with `x-ratelimit-remaining: 42` and `x-ratelimit-reset: 30`.
        target.sync_state(Window::Minute, 42).reset_in(30.seconds()).await?;

        Ok(())
    })
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The next calls wait as if the API had counted them. The target of a call also has these
methods:

| Method | What it does |
| --- | --- |
| `get_remaining(Window::Minute)` | How many calls the window still allows |
| `get_reset_at(Window::Minute)` | When the oldest call leaves the window, or now when it has none |
| `update_remaining(Window::Minute, 42)` | Change how many calls the window allows, and keep its reset |
| `update_reset_at(Window::Minute, 30.seconds())` | Move the reset of the window, and keep the calls in it |

The window must be one of the rules of the target, or they fail with
`ThrottleError::WindowNotFound`. A reset more than 365 days ahead fails with
`ThrottleError::ResetTooFar`: the header was likely a date, and not the seconds until the
reset.

You may also reach the counters of a target outside of a call with `get_target()`:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let throttle = Throttle::build("guide:throttle:get_target").add_rule(Rule::per_month(200_000));
let target = throttle.get_target(Target::new("main"))?;

assert_eq!(target.get_remaining(Window::Month).await?, 200_000);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Watching the Queue

`on_pending()` runs a function each time a call waits, so you may write it in a log. Its
`reason` says why:

| Reason | When |
| --- | --- |
| `Reason::Concurrency` | The call waits for the calls that run, because of `max_concurrent()` |
| `Reason::RateLimit` | The call waits `delay` for the rules, or for the cooldown of its target |
| `Reason::Cooldown` | A failure gave the target a cooldown of `delay` |

```rust
# use athenna::prelude::*;
let throttle = Throttle::build("example_api")
    .add_rule(Rule::per_second(10))
    .on_pending(|pending| {
        if pending.reason == Reason::RateLimit {
            println!("{} waits {:?}", pending.key, pending.delay);
        }
    });
```

The throttle also tells how its queue is:

| Method | What it returns |
| --- | --- |
| `get_queued_count()` | How many calls wait, for their turn or for a rule |
| `get_active_count()` | How many functions run now |
| `get_available_in()` | How long until a waiting call tries again, or zero |

## Where the Counters Live

The counters live in the default store of the cache. You may choose another store with
`store()`:

```rust
# use athenna::prelude::*;
let throttle = Throttle::build("example_api")
    .store("throttle")
    .add_rule(Rule::per_second(10));
```

Each target keeps one value in the store, with its calls in each window and its cooldown.
The value expires by itself after the longest window, or after the cooldown or the reset
that the API gave, when they end later. A value that is not the one of a throttle counts as
no calls.

### Choosing a Store

The counters must stay in the store until their window ends, so give the throttle a store
of its own:

- A `memory` store keeps `max_items` values, and drops the one used the longest time ago to
  make room. When other values fill it, the counters leave the store, and the throttle
  forgets the calls.
- `max_entry_size` drops a value that is too big. The calls of one window take up to about
  20 KB, so leave it without a limit, or with room for every rule.
- A store with `.enabled(false)` keeps nothing, so the rules never hold a call.

```rust standalone_crate
# use athenna::prelude::*;
#[config]
fn cache() -> CacheConfig {
    CacheConfig {
        stores: CacheConfig::stores([
            ("memory", StoreConfig::memory()),
            ("throttle", StoreConfig::memory()),
        ]),
        ..CacheConfig::default()
    }
}
#
# assert!(Config::get::<CacheConfig>().stores.contains_key("throttle"));
```

### Many Servers

With a `redis` store, every server shares the counters, so all of them together never go
over a rule. Each change of the counters takes a lock of the store, `throttle:{key}`, so
two servers never change them at the same time. The lock lives for 15 seconds at most, so a
server that dies with it only holds the others for that time. A call tries the lock for 16
seconds at most, or until its timeout, and then fails.

Each change takes the lock, reads the counters, writes them and releases the lock, so a
call talks to Redis up to four times for each target it tries. When Redis is down, the call
does not wait for it: it fails with the error of the cache.

The counters keep the time of the clock of the server, so the clocks of your servers must
agree, as they do with NTP.

## Clearing the Counters

`truncate()` deletes the counters of the throttle and of its targets, and nothing else of
the store:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let throttle = Throttle::build("guide:throttle:truncate")
    .add_rule(Rule::per_second(10))
    .add_target(Target::new("first"));

throttle.truncate().await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Errors

The errors of a throttle are `ThrottleError`. `schedule()` returns them as an `Exception`,
and the errors of the store keep the status and the code of the cache:

| Error | Code | When |
| --- | --- | --- |
| `MissingRule` | `E_MISSING_RULE_ERROR` | The throttle has no rule, and one of its targets has none either |
| `WindowNotFound` | `E_MISSING_WINDOW_ERROR` | No rule of the target uses the window asked |
| `MixedMetadata` | `E_MIXED_METADATA_ERROR` | The targets have different types of metadata |
| `NotBound` | `E_TARGET_NOT_BOUND_ERROR` | The target came from `Target::new()`, and not from a throttle |
| `ResetTooFar` | `E_RESET_TOO_FAR_ERROR` | The reset is more than 365 days ahead |
| `Timeout` | `E_THROTTLE_TIMEOUT_ERROR` | The call would wait longer than its timeout. Its status is 504 |
| `Interrupted` | `E_THROTTLE_INTERRUPTED_ERROR` | The change of the counters stopped, as when the program shuts down |
| `Cache` | `E_THROTTLE_STORE_ERROR` | The store failed |

## Testing

A test cannot wait a whole minute for a rule. `window()` changes the size of a window, so
the rule per minute resets every 100 milliseconds:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let throttle = Throttle::build("guide:throttle:testing")
    .add_rule(Rule::per_minute(1))
    .window(Window::Minute, 100.milliseconds());

throttle.schedule(async |_| Ok(())).await?;
throttle.schedule(async |_| Ok(())).await?; // waits 100 milliseconds
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The counters keep the time of the clock, so do not pause the time of Tokio in these tests:
its windows would never end. A test points the store of the throttle to `memory` with
`Config::set()`, so it needs no Redis:

```rust standalone_crate
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Config::set("cache.stores.throttle", StoreConfig::memory())?;

let throttle = Throttle::build("example_api")
    .store("throttle")
    .add_rule(Rule::per_second(10));

throttle.schedule(async |_| Ok(())).await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

Each test runs in a program of its own, so it starts with the counters empty. To test what
your code does when a call would wait too long, give the throttle a short timeout with
`Config::set("throttle.timeout", 100.milliseconds())`.
