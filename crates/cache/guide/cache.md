# Cache

> **TL;DR** Keep a slow result for a while with `Cache::set()` and read it back with
> `Cache::get()`. The code is the same in memory and in Redis, and with
> `Cache::lock()` only one owner at a time does a piece of work.

- [Introduction](#introduction)
- [Configuration](#configuration)
    - [Redis](#redis)
- [Cache Usage](#cache-usage)
    - [Obtaining a Cache Instance](#obtaining-a-cache-instance)
    - [Retrieving Items From the Cache](#retrieving-items-from-the-cache)
    - [Storing Items in the Cache](#storing-items-in-the-cache)
    - [Removing Items From the Cache](#removing-items-from-the-cache)
    - [How Values Are Kept](#how-values-are-kept)
- [Atomic Locks](#atomic-locks)
    - [Managing Locks](#managing-locks)
    - [Waiting for a Lock](#waiting-for-a-lock)
- [The Redis Connection](#the-redis-connection)
- [Custom Drivers](#custom-drivers)
- [Testing](#testing)

## Introduction

Some of the work of your application is slow: a query that adds up a whole table, or a call
to an API that takes a second to answer. The cache keeps its result for a while, so the next
request reads it at once. Athenna gives you one API for a cache in the memory of the program
and for one in Redis, and your code reads and writes the values in the same way on both:

```rust
use athenna::prelude::*;

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Cache::set("guide:intro", "Hello Ana").ttl(10.minutes()).await?;

assert_eq!(Cache::get::<String>("guide:intro").await?.as_deref(), Some("Hello Ana"));
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Configuration

The values live in stores. Each store has a name and a driver, which decides where its
values are. The stores live in the `cache` section, `CacheConfig`, and `CACHE_STORE` chooses
the default store, `memory` when it is not set. Without a configuration, Athenna has these
stores:

| Store | Where the values are |
| --- | --- |
| `memory` | The memory of the program, with 1000 values at most |
| `redis` | The Redis of `REDIS_URL`, with the feature `redis` |

Return the section from a `#[config]` function to create your own stores. Each store starts
with its driver, and its options come after it:

```rust standalone_crate
use athenna::prelude::*;

#[config]
fn cache() -> CacheConfig {
    CacheConfig {
        stores: CacheConfig::stores([
            ("memory", StoreConfig::memory()),
            ("sessions", StoreConfig::memory().max_items(10_000).ttl(2.hours())),
        ]),
        ..CacheConfig::default()
    }
}

assert_eq!(Config::get::<CacheConfig>().stores["sessions"].max_items, Some(10_000));
```

These are the options of a store:

| Option | What it does |
| --- | --- |
| `.ttl(10.minutes())` | How long a value lives when `set()` has no `.ttl()`. Without both, it never expires |
| `.enabled(false)` | Turns the store off: every read misses and every write is dropped |
| `.max_items(10_000)` | For `memory`: how many values it keeps. When it is full, the value used the longest time ago leaves |
| `.max_entry_size(1024)` | For `memory`: the most bytes of one value. A bigger value is not kept |
| `.prefix(env("CACHE_PREFIX", ""))` | For `redis`: the keys become `prefix:key`, so two applications may share a database |
| `.database(2)` | For `redis`: the number of the database. It wins over the one of the URL |

A value just written is always kept: the store drops older values to make room for it.

### Redis

The driver `redis` needs the feature `redis` of Athenna. It works with Redis and Valkey:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["redis"] }
```

Its store is `StoreConfig::redis()`, with the URL of the server. The URL is a `String`, so
`env("REDIS_URL", "")` reads it from the `.env` file and a text written in the code needs
`.into()`. Use `rediss://` for a server with TLS:

```rust standalone_crate
# use athenna::prelude::*;
#[config]
fn cache() -> CacheConfig {
    CacheConfig {
        stores: CacheConfig::stores([
            ("memory", StoreConfig::memory()),
            ("redis", StoreConfig::redis(env("REDIS_URL", "")).prefix("orders".into())),
        ]),
        ..CacheConfig::default()
    }
}
#
# assert_eq!(Config::get::<CacheConfig>().stores["redis"].driver, "redis");
```

The number of the database is the option `.database()`, or the path of the URL, as
`redis://localhost:6379/2`, or its query, as `?database=2`, or 0. Without a URL, the store
uses `.host()`, `.port()`, `.credentials()` and `.protocol()`, and the host is `127.0.0.1`
when it has none.

The connection opens on the first command, so the application starts even with Redis down,
and the stores of the same database share it. While Redis is down, each command fails with
`CacheError::Redis`: at once when the server refuses the connection, and in 3 seconds when
it does not answer. The next command after Redis comes back works again. The errors never
have the URL of the store nor its password.

## Cache Usage

### Obtaining a Cache Instance

The functions of `Cache` use the default store. You may reach another store with
`Cache::store()`, which returns a `Store` that is cheap to clone:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let store = Cache::store("memory")?;

store.set("guide:store", 42).await?;

assert_eq!(store.get::<u64>("guide:store").await?, Some(42));
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A store that is not in the configuration fails with `CacheError::NotConfigured`, and the
name `default` is the default store. The same store with other options, as a shorter TTL,
comes from `with_options()`, and the store of the configuration does not change:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let short = Cache::store("memory")?.with_options(|config| config.ttl(30.seconds()))?;

short.set("guide:short", true).await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Retrieving Items From the Cache

The `get()` function reads a value, as the type you ask. It returns `None` when the key is
missing or expired, so a default value is an `unwrap_or()`:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let name = Cache::get::<String>("guide:missing").await?.unwrap_or("Ana".into());

assert_eq!(name, "Ana");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A value that does not convert to the type you ask, as after a deploy that changed a struct,
fails with `CacheError::Decode`. The message has the key, never the value.

#### Checking for Item Existence

The `has()` function tells if the key exists, even when its value is empty:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Cache::set("guide:empty", "").await?;

assert!(Cache::has("guide:empty").await?);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

#### Retrieve and Store

You may read a value and, when it is missing, compute and keep it, with `remember()`. The
function runs only on a miss, and its value is kept for the `.ttl()`:

```rust
# use athenna::prelude::*;
# async fn count_users() -> Result<u64> { Ok(42) }
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let users: u64 = Cache::remember("guide:users", || async { count_users().await })
    .ttl(10.minutes())
    .await?;

assert_eq!(users, 42);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

When the function fails, nothing is kept and its error comes back. A value that does not
convert to the type counts as missing, so `remember()` runs the function again. When many
requests of the same program miss the key at once, only one of them runs the function and
the others wait for its value. To run it once among many servers, use an
[atomic lock](#atomic-locks).

The function may borrow what your code has, as the fields of a service:

```rust
# use athenna::prelude::*;
struct Reports {
    total: u64,
}

impl Reports {
    async fn total(&self) -> Result<u64> {
        Cache::remember("guide:reports", || async { Ok::<_, Exception>(self.total) })
            .ttl(1.hours())
            .await
    }
}
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
# assert_eq!(Reports { total: 7 }.total().await?, 7);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

#### Retrieve and Delete

The `pull()` function reads a value and deletes it, in one step: two requests never read the
same value, so it fits a code that is used once:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Cache::set("guide:code", "482910").ttl(5.minutes()).await?;

assert_eq!(Cache::pull::<String>("guide:code").await?.as_deref(), Some("482910"));
assert_eq!(Cache::pull::<String>("guide:code").await?, None);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Storing Items in the Cache

The `set()` function keeps a value, replacing what the key had. `.ttl()` chooses how long it
lives, and without it the value lives the `ttl` of the store, or forever when the store has
none:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Cache::set("guide:set", vec![1, 2, 3]).ttl(1.days()).await?;
Cache::set("guide:forever", "Lima").await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

Any value that `serde` writes may be kept, and read back as its type:

```rust
# use athenna::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Plan {
    name: String,
    price: u64,
}
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {

Cache::set("guide:plan", Plan { name: "Pro".into(), price: 99 }).await?;

let plan = Cache::get::<Plan>("guide:plan").await?;

assert_eq!(plan.map(|plan| plan.price), Some(99));
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

#### Store if Not Present

The `add()` function keeps the value only when the key is missing, and returns `true` when
it kept it. It is one step, so two requests, or two servers, never both win. It fits a work
that must run once, as the webhook of a payment that arrives twice:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
if Cache::add("guide:payment:7", true).ttl(1.days()).await? {
    // Only the first webhook gets here...
}

assert!(!Cache::add("guide:payment:7", true).ttl(1.days()).await?);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Removing Items From the Cache

The `delete()` function removes a key, and a key that does not exist is no error. The
`truncate()` function removes every key of the store:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Cache::delete("guide:set").await?;

Cache::store("memory")?.truncate().await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

> **Warning**
> In Redis, `truncate()` removes the keys of the prefix of the store. A store without a
> prefix removes every key of its database, even the ones of other applications, so keep
> the cache in a database of its own.

### How Values Are Kept

A text is kept as it is, and any other value as JSON: the text `"482910"` is kept as
`482910`, and a struct as `{"name":"Pro","price":99}`. A script of Lua, or another program
that shares the Redis, reads them as they are. A value is read as JSON first and, when it is
not of the type you ask, as the text it is, so a `String` reads `482910` and a `u64` reads it
too.

The one value that does not come back as it went is a text that is itself a JSON text, in
quotes: `"\"Ana\""` comes back as `Ana`.

## Atomic Locks

A lock lets one owner run a work at a time, even among many servers when the store is
`redis`. It lives its `ttl` at most, so a server that dies holding it never holds it
forever: choose a `ttl` longer than the work.

### Managing Locks

The `Cache::lock()` function gives a lock, by its name and its `ttl`. The `get()` function
of the lock runs your function holding it, and releases it after, even when the function
fails. It returns `None` without running the function when someone else holds the lock:

```rust
# use athenna::prelude::*;
# async fn send_invoices() -> Result<u64> { Ok(3) }
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let sent = Cache::lock("guide:invoices", 10.minutes())
    .get(|| async { send_invoices().await })
    .await?;

assert_eq!(sent, Some(3));
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

You may also acquire and release the lock yourself. `acquire()` returns `true` when the
lock is yours now:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let lock = Cache::lock("guide:reports", 10.seconds());

if lock.acquire().await? {
    // Only one request builds the report...

    lock.release().await?;
}
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

Each lock has its own owner, a random id from `owner()`, so only it releases what it
acquired: a lock that expired and was acquired by another owner stays with that owner. In
the store, the key of a lock is `lock:` and its name.

### Waiting for a Lock

The `block()` function waits until the lock is free and holds it, for the time you give at
most. When someone else holds it all that time, it fails with `CacheError::LockTimeout`,
which answers `423`:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let lock = Cache::lock("guide:stock", 10.seconds());

lock.block(5.seconds()).await?;
// Update the stock...
lock.release().await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## The Redis Connection

The cache covers the common work. For anything else, as a script of Lua over the values of
the store, the `RedisDriver` gives its connection with `client()`, and `key()` gives the key
of the store with its prefix. The crate `redis` comes with Athenna, in the same version as
the store:

```rust no_run
# use athenna::prelude::*;
use athenna::cache::RedisDriver;
use athenna::cache::redis::Script;

# async fn run() -> Result<()> {
let store = Cache::store("redis")?;

if let Some(redis) = store.driver::<RedisDriver>() {
    let mut connection = redis.client().await?;
    let total: u64 = Script::new("return redis.call('INCRBY', KEYS[1], ARGV[1])")
        .key(redis.key("visits"))
        .arg(1)
        .invoke_async(&mut connection)
        .await?;
}
# Ok(())
# }
```

The connection is shared by the stores of the same database, and comes back by itself after
Redis restarts.

## Custom Drivers

A driver keeps texts, and the store does the rest: the types, the TTL of the store and the
store that is off. You may write your own driver by implementing the `Driver` trait, and
create it with `StoreFactory::create_driver()`. Its function receives the name of the store
and its configuration, with the options of `StoreConfig::option()`:

```rust standalone_crate
# use athenna::prelude::*;
use athenna::cache::{Driver, StoreFactory};
use std::collections::HashMap;
use std::sync::Mutex;

/// Keeps the values in a map, without TTL.
#[derive(Default)]
struct MapDriver {
    values: Mutex<HashMap<String, String>>,
}

impl Driver for MapDriver {
    async fn get(&self, key: &str) -> Result<Option<String>, CacheError> {
        Ok(self.values.lock().unwrap_or_else(|error| error.into_inner()).get(key).cloned())
    }

    async fn set(&self, key: &str, value: String, _: Option<Duration>) -> Result<(), CacheError> {
        self.values.lock().unwrap_or_else(|error| error.into_inner()).insert(key.into(), value);
        Ok(())
    }

    async fn add(&self, key: &str, value: String, _: Option<Duration>) -> Result<bool, CacheError> {
        let mut values = self.values.lock().unwrap_or_else(|error| error.into_inner());

        if values.contains_key(key) {
            return Ok(false);
        }

        values.insert(key.into(), value);
        Ok(true)
    }

    async fn delete(&self, key: &str) -> Result<(), CacheError> {
        self.values.lock().unwrap_or_else(|error| error.into_inner()).remove(key);
        Ok(())
    }

    async fn truncate(&self) -> Result<(), CacheError> {
        self.values.lock().unwrap_or_else(|error| error.into_inner()).clear();
        Ok(())
    }
}
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {

StoreFactory::create_driver("map", |_store, _config| Ok(MapDriver::default()));
Config::set("cache.stores.map", StoreConfig::new("map").option("pool_size", 8))?;

Cache::store("map")?.set("name", "Ana").await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

`has()` and `pull()` come from `get()` and `delete()` when your driver does not write them,
so its `pull()` is not one step. A driver that releases locks writes `release_lock()`, which
deletes the lock only when its owner holds it.

## Testing

A test points a store to `memory` with `Config::set()`, so the code under test keeps calling
`Cache::store("redis")` and needs no Redis. Each test runs in a program of its own, so it
starts with the cache empty:

```rust standalone_crate
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Config::set("cache.stores.redis", StoreConfig::memory())?;

// The code under test...
Cache::store("redis")?.set("users:1:name", "Ana").await?;

assert!(Cache::store("redis")?.has("users:1:name").await?);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

To test the code as it runs without a cache, turn the store off with
`StoreConfig::memory().enabled(false)`: every read misses, so `remember()` always runs its
function. A store that is off keeps nothing, so `add()` and the `acquire()` of a lock return
`true` for everyone: nothing is exclusive on it.
