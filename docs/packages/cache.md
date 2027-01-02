# cache

> Keep values in memory or in Redis for some time.

- Crate: `athenna-cache`
- In Rust: moka for `memory`, and redis with the feature `redis`, which uses the rustls of `common` for `rediss://`
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md)
- Guide: [Cache](../../crates/cache/guide/cache.md)

## Decisions

- `Cache::store("redis")?` returns a `Result` and gives a `Store`, cheap to clone. The functions of `Cache` itself use the default store, from `CACHE_STORE` (`memory` when it is not set).
- The values have a type: anything that `serde` writes. A text is kept as it is and any other value as JSON, the keys are `prefix:key`, and the database comes from the URL, so a script of Lua and another program that shares the Redis read the same values (decided on 2026-12-25).
- `get()` returns `None` for a missing key, and fails with `CacheError::Decode` for a value that does not convert to the type. `remember()` treats that value as missing and runs its function again, as Laravel (decided on 2026-12-25).
- The TTL is optional: `.ttl()` after the call, else the `ttl` of the store, else no expiry (decided on 2026-12-25).
- `truncate()` deletes the keys of `prefix:*`, with the characters of a pattern escaped, or the whole database when the store has no prefix (decided on 2026-12-25).
- `add()`, `remember()` and `lock()` use the names of Laravel (decided on 2026-12-25). A lock has `acquire()`, `release()`, `get()`, `block()` and `owner()`.
- The options of the stores are `StoreConfig`: `StoreConfig::memory()` and `StoreConfig::redis(url)`, then `.ttl()`, `.prefix()`, `.enabled()`, `.max_items()`, `.max_entry_size()`, `.database()` and the others. The texts are `String`s, so `env()` fills them, and an empty text is no option.
- `RedisDriver::client()` gives the `ConnectionManager` of redis, and `key()` the key with the prefix. The crate `redis` is re-exported as `athenna::cache::redis`.
- The hidden `RedisDriver::listen()` opens a connection that only hears a channel of pub/sub, for the channels of `websocket` (2027-01-01). It is not the shared one, which only runs commands.
- A driver of the project implements the trait `Driver` and is created with `StoreFactory::create_driver(name, |store, config| ...)`.
- Each action writes a `debug` event of `tracing`, with the store and the key, never the value.
- `CacheProvider` builds the driver of each store when the application starts, without reaching Redis, and closes the connections on the shutdown.
- The tests of the store `redis` use a Redis in the port 6382, which `cargo xtask check` and `cargo xtask redis` start with Docker when none answers there.

## Compared with Laravel for Rust

| Athenna | Laravel for Rust |
| --- | --- |
| `Cache::set("key", value).ttl(10.minutes()).await?` | `cache::put("key", value, 10.minutes())` |
| `Cache::set("key", value).await?`, without expiry | Every value has a TTL |
| `Cache::get::<T>("key").await?` gives an `Option` | `cache::get("key")` |
| `Cache::delete()` and `truncate()` | `forget()` and `flush()` |
| `Cache::remember("key", \|\| async { .. }).ttl(ttl)` | `cache::remember(key, ttl, async \|\| ..)` |
| `Cache::lock("name", ttl).get(\|\| async { .. })` | `cache::lock(name, ttl)?.get(async \|\| ..)` |
| A text is kept as it is | Every value is kept as JSON |
| `Config::set("cache.stores.redis", StoreConfig::memory())` in a test | The memory store in the tests |

## Security

- The errors and the `Debug` of a store never have a value, the URL of Redis or its password: `url` and `password` are `Secret`.
- `pull()` is one step in `memory` and in `redis` (`GETDEL`): two requests never read the same value, and a value that expired never comes back.
- A lock is released only by its owner, a random id, with a script of Lua in `redis`.

## Performance and memory

- `memory` always has a limit, 1000 values when it has no `max_items`, and drops the value used the longest time ago: a value just written is always kept.
- When many requests of the same program miss the key of a `remember()`, only one runs the function.
- Each store builds its driver once, and again only when its configuration changes. The stores of the same Redis database share one connection, whatever their other options. It opens on the first command and comes back by itself after Redis restarts. While Redis is down, a command fails at once when the server refuses the connection, and in 3 seconds when it does not answer (measured on 2026-12-25).
- Each thread keeps a copy of the stores it built while the configuration does not change, so `Cache::get()` takes no lock. On `memory`, it takes about 0.2–0.5 µs with one thread and 2 µs with 8 threads at once, almost all of it in moka (measured on 2026-12-25 in release).
- `truncate()` deletes in pages of 500 keys with `SCAN`, never `KEYS`.
