# athenna-cache

> One API for memory and Redis caches.

Part of the [Athenna Framework](https://athenna.io). `Cache` keeps values in the stores of
the configuration: `memory`, in the memory of the program, or `redis`, for Redis and Valkey,
with the feature `redis`. Any value that `serde` writes is kept, and read back as its type.
The options of an action come after it, and `.await` runs it.

```rust
use athenna_cache::prelude::*;

Cache::set("users:1:name", "Ana").ttl(10.minutes()).await?;

let name = Cache::get::<String>("users:1:name").await?;
let users: u64 = Cache::remember("users:count", || async { count_users().await })
    .ttl(10.minutes())
    .await?;

if Cache::add("payments:7:paid", true).ttl(1.days()).await? {
    // Only the first webhook of the payment gets here...
}

let sent = Cache::lock("invoices", 5.minutes()).get(|| async { send_invoices().await }).await?;
```

## Installation

Install only this crate:

```toml
[dependencies]
athenna-cache = { version = "0.1", features = ["redis"] }
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["cache", "redis"] }
```
