# Concurrency

> **TL;DR** `concurrently()` runs many operations at the same time and gives the results
> in order. `sleep()` pauses without blocking, `Timeout` gives up on what takes too long,
> and `Retry` tries again what failed.

- [Introduction](#introduction)
- [Running Operations Concurrently](#running-operations-concurrently)
    - [Keeping Your List](#keeping-your-list)
    - [Limiting Concurrency](#limiting-concurrency)
    - [Failed Operations](#failed-operations)
- [Pausing Execution](#pausing-execution)
    - [Waiting for a Condition](#waiting-for-a-condition)
    - [Pausing Outside of Async Code](#pausing-outside-of-async-code)
- [Time Limits](#time-limits)
    - [Default Values](#default-values)
- [Retrying Operations](#retrying-operations)
    - [Choosing the Errors](#choosing-the-errors)
    - [Retry Limits](#retry-limits)
    - [Sharing a Retrier](#sharing-a-retrier)

## Introduction

Most of the time of a request is spent waiting: for the database, for an API, for a file.
Athenna gives you a few helpers to wait well. You may run many operations at the same
time, pause for a moment, give up on an operation that takes too long, and try again an
operation that failed.

The `async` helpers of this page run on Tokio. An Athenna application already runs inside
of it, and outside of Tokio they panic. This is how you would load a few users at once:

```rust
use athenna::prelude::*;

async fn find_name(id: u32) -> Result<String> {
    Ok(format!("User {id}"))
}

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let names = vec![1, 2, 3]
    .concurrently(async |id| find_name(id).await)
    .await?;

assert_eq!(names, ["User 1", "User 2", "User 3"]);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Running Operations Concurrently

`concurrently()` runs an `async` function for each item, all at the same time, and waits
for the end of all. It works with everything that a `for` accepts: a `Vec`, a map, a
range or an iterator.

The results come in the order of the items, no matter which one ends first:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let waits = vec![3, 1, 2]
    .concurrently(async |millis| {
        sleep(millis.milliseconds()).await;

        Ok(millis)
    })
    .await?;

assert_eq!(waits, [3, 1, 2]);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

`concurrently()` is for work that waits, such as queries and requests. It does not make a
heavy calculation faster, because every item runs on the same thread.

### Keeping Your List

`concurrently()` uses the list up. You may call it on `iter()` to keep the list, and on
`iter().enumerate()` to receive the position of each item too:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let names = vec!["Ana", "Bia"];

let lines = names
    .iter()
    .enumerate()
    .concurrently(async |(position, name)| Ok(format!("{}. {name}", position + 1)))
    .await?;

assert_eq!(lines, ["1. Ana", "2. Bia"]);
assert_eq!(names.len(), 2);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Limiting Concurrency

A large list would start thousands of operations at once, and an API or a database may
refuse so many. `concurrently_with_limit()` runs only some items at the same time. The
next item starts when another one ends:

```rust
# use athenna::prelude::*;
# async fn send_email(id: u32) -> Result<u32> { Ok(id) }
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let sent = (1..=500)
    .concurrently_with_limit(20, async |id| send_email(id).await)
    .await?;

assert_eq!(sent.len(), 500);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A limit of `0` is the same as `1`.

### Failed Operations

When an item fails, `concurrently()` returns its error at once, and cancels the items that
are still running. With a limit, the items that did not start never do:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let result = vec![1, 2, 3]
    .concurrently(async |id| match id {
        2 => Err(Exception::new("the user 2 was not found").status(404)),
        id => Ok(id),
    })
    .await;

assert_eq!(result.unwrap_err().status, 404);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

To go on in spite of the errors, return each error as a value, such as with `ok()`:

```rust
# use athenna::prelude::*;
# async fn find_name(id: u32) -> Result<String> {
#     match id {
#         2 => Err(Exception::new("the user 2 was not found").status(404)),
#         id => Ok(format!("User {id}")),
#     }
# }
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let names = vec![1, 2, 3]
    .concurrently(async |id| Ok(find_name(id).await.ok()))
    .await?;

assert_eq!(names, [Some("User 1".to_string()), None, Some("User 3".to_string())]);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Pausing Execution

`sleep()` waits for some time without blocking: the other requests and tasks go on in the
meantime. Write the time with `milliseconds()`, `seconds()`, `minutes()` and the other
methods of [Dates and Time](dates.md), such as `1.minutes() + 30.seconds()`:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
sleep(5.milliseconds()).await;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

Without `.await`, `sleep()` does nothing at all.

### Waiting for a Condition

`sleep_while()` waits while a condition is true, and checks it again after each wait. The
condition is checked before the first wait, so a false condition never waits:

```rust
# use athenna::prelude::*;
use std::sync::atomic::{AtomicU8, Ordering};

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let pending = AtomicU8::new(3);

sleep_while(1.milliseconds(), async || pending.fetch_sub(1, Ordering::Relaxed) > 1).await;

assert_eq!(pending.into_inner(), 0);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The condition has no limit. When it may never change, wrap the wait in a
[time limit](#time-limits).

### Pausing Outside of Async Code

`sleep_sync()` and `sleep_while_sync()` do the same, but they block the thread. Use them
only in code that is not `async`, such as a script or a `build.rs`:

```rust
# use athenna::prelude::*;
let mut pending = 3;

sleep_sync(1.milliseconds());
sleep_while_sync(1.milliseconds(), || {
    pending -= 1;
    pending > 0
});

assert_eq!(pending, 0);
```

Inside an `async` function, `sleep_sync()` also stops the other requests that share the
thread, so use `sleep()` there.

## Time Limits

`Timeout` stops waiting for an operation that takes too long. Give it the operation with
`when()`, the limit with `after()`, and start it with `race()`. The operation may be any
`async` function that returns a `Result`, or something that you would `await`, such as a
[process](processes.md):

```rust
# use athenna::prelude::*;
async fn count_users() -> Result<u32> {
    Ok(42)
}

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let total = Timeout::when(count_users())
    .after(10.milliseconds())
    .race()
    .await?;

assert_eq!(total, 42);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

When the time ends first, `race()` fails with an `Exception` with the status 504 and the
code `E_TIMEOUT`:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let slow = async {
    sleep(50.milliseconds()).await;

    Ok::<_, Exception>(42)
};

let error = Timeout::when(slow).after(1.milliseconds()).race().await.unwrap_err();

assert_eq!(error.status, 504);
assert_eq!(error.code, "E_TIMEOUT");
assert_eq!(error.message, "it did not finish in 1ms");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

With an `async` block, end it with `Ok::<_, Exception>(value)`, as above, so the compiler
knows the type of the error.

When the time ends, the operation is canceled: it stops at its current `.await` and never
goes on. What it already did, such as a request it sent, is not undone.

### Default Values

You may answer with a value instead of an error. `on_timeout()` gives the value when the
time ends, and `on_error()` gives it when the operation fails before the end:

```rust
# use athenna::prelude::*;
async fn find_avatar(id: u32) -> Result<Option<String>> {
    sleep(50.milliseconds()).await;

    Ok(Some(format!("https://cdn.example.com/avatars/{id}.png")))
}

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let avatar = Timeout::when(find_avatar(1))
    .after(1.milliseconds())
    .on_timeout(|| None)
    .on_error(|error| {
        eprintln!("{error:?}");
        None
    })
    .race()
    .await?;

assert_eq!(avatar, None);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

Write the error in a log inside `on_error()`, or nobody will know about it. When the
result is not an `Option`, but nothing is a good answer for a failure, end with `ok()`:

```rust
# use athenna::prelude::*;
# async fn find_status(id: u32) -> Result<String> {
#     sleep(50.milliseconds()).await;
#     Ok(format!("User {id} is online"))
# }
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let status = Timeout::when(find_status(1)).after(1.milliseconds()).race().await.ok();

assert_eq!(status, None);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

These are the methods of a time limit:

| Method | What it does |
| --- | --- |
| `Timeout::when(work)` | Chooses the operation, and returns a `TimeoutWork` |
| `after(time)` | Chooses how long to wait, and returns a `TimeoutBuilder` |
| `on_timeout(\|\| value)` | The value to return when the time ends |
| `on_error(\|error\| value)` | The value to return when the operation fails |
| `race()` | Starts the operation, and waits for the result or for the end of the time |

Nothing happens until `race().await`.

## Retrying Operations

`Retry` tries an operation again when it fails, and waits a little more each time. Start
with `Retry::build()`, choose which errors deserve another try with `when_error()`, and
run the operation with `retry()`:

```rust
# use athenna::prelude::*;
use std::sync::atomic::{AtomicU8, Ordering};

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let attempts = AtomicU8::new(0);

let result = Retry::build()
    .when_error(|error| error.status == 503)
    .retry(async || match attempts.fetch_add(1, Ordering::Relaxed) {
        0 => Err(Exception::new("the server is busy").status(503)),
        _ => Ok("sent"),
    })
    .await?;

assert_eq!(result, "sent");
assert_eq!(attempts.into_inner(), 2);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

> [!WARNING]
> Retrying runs the whole function again, from the start. Only retry operations that are
> safe to repeat. Think of what happens when a payment worked, and only its answer was
> lost.

### Choosing the Errors

`when_error()` receives each error as an `Exception`. The errors that it does not accept
are returned at once, without another try:

```rust
# use athenna::prelude::*;
use std::sync::atomic::{AtomicU8, Ordering};

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let attempts = AtomicU8::new(0);

let result: Result<()> = Retry::build()
    .when_error(|error| error.status == 503)
    .retry(async || {
        attempts.fetch_add(1, Ordering::Relaxed);

        Err(Exception::new("the field email is missing").status(422))
    })
    .await;

assert_eq!(result.unwrap_err().status, 422);
assert_eq!(attempts.into_inner(), 1);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

Never accept every error: a request with a wrong field fails the same way every time.

### Retry Limits

By default, `Retry` tries for 1 minute, counting from the first failure, and waits at most
100 milliseconds between two tries. The first waits are very short, and they grow until
this limit. When the time ends, `retry()` returns the first error, which is usually the
cause of the others:

```rust
# use athenna::prelude::*;
# use std::sync::atomic::{AtomicU32, Ordering};
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let attempts = AtomicU32::new(0);
let result: Result<()> = Retry::build()
    .set_timeout(20.milliseconds())
    .set_max_delay(5.milliseconds())
    .when_error(|error| error.status == 429)
    .retry(async || {
        let attempt = attempts.fetch_add(1, Ordering::Relaxed) + 1;

        Err(Exception::new(format!("slow down {attempt}")).status(429))
    })
    .await;

assert_eq!(result.unwrap_err().message, "slow down 1");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

For an API of someone else, choose a delay of at least some seconds, such as
`set_max_delay(30.seconds())`. `set_timeout()` does not stop a try that never ends. For
that, put a [time limit](#time-limits) inside the function.

To stop the tries before the time, give `retry()` a
[time limit](#time-limits) too. When it is dropped, no other try starts:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let retrier = Retry::build().when_error(|error| error.status == 503);
let result = Timeout::when(retrier.retry(async || Err::<(), _>(Exception::new("busy").status(503))))
    .after(20.milliseconds())
    .race()
    .await;

assert!(result.is_err());
assert_eq!(retrier.working(), 0);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Sharing a Retrier

`when_error()` returns a `Retrier`, which you may keep and use many times. `set_concurrency()`
chooses how many calls to its `retry()` may run at the same time. The others wait for
their turn. It is 1000 by default:

```rust
# use athenna::prelude::*;
# async fn find_name(id: u32) -> Result<String> { Ok(format!("User {id}")) }
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let retrier = Retry::build()
    .set_concurrency(2)
    .when_error(|error| error.status == 503);

let names = vec![1, 2, 3]
    .concurrently(async |id| retrier.retry(async || find_name(id).await).await)
    .await?;

assert_eq!(names, ["User 1", "User 2", "User 3"]);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

These are the methods of `Retry`:

| Method | What it does |
| --- | --- |
| `Retry::build()` | Starts a `RetryBuilder` with the default limits |
| `set_timeout(time)` | For how long to try, counting from the first failure. 1 minute by default |
| `set_max_delay(time)` | The longest wait between two tries. 100 milliseconds by default |
| `set_concurrency(amount)` | How many calls to `retry()` may run at the same time. 1000 by default |
| `when_error(\|error\| bool)` | Which errors deserve another try. Returns a `Retrier` |
| `retry(async \|\| ...)` | Runs the function until it works, or until the time ends |
| `retrying()` | How many calls wait for their next try |
| `pending()` | How many calls wait for their turn, because of `set_concurrency()` |
| `working()` | How many calls started and did not end yet |
