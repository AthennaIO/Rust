# throttle

> Respect the rate limits of the APIs that an application calls.

- Crate: `athenna-throttle`
- In Rust: the locks and the stores of `athenna-cache`, and the queue on tokio
- Depends on: [common](common.md), [config](config.md), [cache](cache.md)
- Guide: [Throttle](../../crates/throttle/guide/throttle.md)

## Decisions

- The package and the helper are named `throttle`, `Throttle` and `ThrottleError` (decided on 2026-12-26). It is not a rate limiter of the requests that the application receives, so it follows no other framework.
- `Throttle::build(key)` receives the key. The store is optional, `store("name")`, and is the default store of the cache when it is not set.
- The rules are `Rule::per_second()` to `Rule::per_month()`, with the enum `Window`. A month is 30 days. `window(Window::Minute, 100.milliseconds())` changes the size of a window, for the tests.
- The windows slide: each one has 1000 slots, and a call counts until the end of its slot, so a call waits at most 1/1000 of the window more than needed, and never less.
- Each target keeps one value in the store, `{key}` without targets and `{key}:{id}` with them: the calls of each window and the cooldown. The value expires after the longest window, the cooldown or the reset that the API gave, whichever ends later. A value that is not the one of a throttle counts as no calls, even when only some of its entries are wrong (approved on 2026-12-26).
- Every change takes `Cache::lock("throttle:{key}")` of the store, in every driver (decided on 2026-12-26). The lock lives 15 seconds at most, and a call gives up after 16 seconds with `CacheError::LockTimeout`, or at its timeout.
- The metadata of the targets has a type, the same for all the targets of a throttle, and the id is required. `Target::new(id).with_metadata(value)`: the setter is not `metadata()`, which is the getter (approved on 2026-12-26).
- The target given to a call has `get_remaining()`, `get_reset_at()`, `update_remaining()`, `update_reset_at()` and `sync_state(window, remaining).reset_in(time)`. The window is the first parameter (approved on 2026-12-26). A reset more than 365 days ahead fails with `ResetTooFar`.
- The retry strategy is a sync function that returns a `Decision`: `fail()`, `retry_same()` or `retry_other()`, with an optional `.cooldown(time)`. It receives the error as an `Exception`, and `error.original::<E>()` gives back the error of the function (approved on 2026-12-26).
- `on_pending()` receives a `PendingContext` with a `Reason`: `Concurrency`, `RateLimit` or `Cooldown`.
- The clones of a throttle share the queue, `max_concurrent()` and the turn of the round robin. Each new throttle starts the round robin at a random target.
- The function of `schedule()` returns `Result<T, Exception>`, as the one of `Retry::retry()`, so `Ok(value)` and `?` need no annotation. It is `Fn`, since a retry runs it again, so the docs write it as `async |target| { ... }`, which borrows the values around it: `|target| async move { ... }` cannot use an owned value from outside (approved on 2026-12-26).
- `timeout(time)` is the most a call waits before its function runs: for its turn, the rules and the lock. Without it, `throttle.timeout` of the section `ThrottleConfig`, from `THROTTLE_TIMEOUT` in seconds, 5 minutes by default (decided on 2026-12-26). When the rules need longer, the call fails at once with `ThrottleError::Timeout` (504) and is not counted. Each retry has a timeout of its own, and a retry that cannot run in time returns the error of the function. The timeout never stops a function that runs.
- There is no signal to cancel a call: dropping its future cancels it, as with `Timeout`.
- `truncate()` deletes only the keys of the throttle and of its targets.
- Every time is a `Duration`: the jitter, the cooldowns, the delays and `get_available_in()`.

## Security

- The `Debug` of a target and the errors never have its metadata, which may be an API key.
- A failure of the store comes back at once with the error of the cache, with its own status and code, and never lets a call through.

## Performance and memory

- A call talks to the store up to four times for each target it tries: the lock, the read, the write and the release.
- Each window keeps 1000 entries at most, about 20 KB in JSON, however many calls it has. A target synced with `sync_state()` keeps one entry.
- A read with `get_remaining()` or `get_reset_at()` never writes nor takes the lock.
- Each change of the counters runs on a task of its own, so a call dropped in the middle never leaves the lock behind.
- The counters keep the time of the clock of the server, so the servers that share a Redis need their clocks in agreement.
