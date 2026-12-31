# athenna-throttle

> Respect the rate limits of the APIs you consume.

Part of the [Athenna Framework](https://athenna.io). A `Throttle` runs the calls to an API in
the order they arrive, and holds each one until its rules have room for it, for 5 minutes
at most by default. It may rotate among many targets, as API keys, retry the calls that
fail and copy the counters that the API sends in its headers. The counters live in a store of `athenna-cache`, so the servers
that share a Redis never go over a rule together.

```rust
use athenna_common::prelude::*;
use athenna_throttle::prelude::*;

let throttle = Throttle::build("example_api")
    .add_rule(Rule::per_minute(600))
    .add_rule(Rule::per_month(200_000))
    .add_target(Target::new("first").with_metadata("first-key"))
    .add_target(Target::new("second").with_metadata("second-key"))
    .retry_strategy(|retry| match retry.error.status {
        429 => Decision::retry_other().cooldown(1.minutes()),
        _ => Decision::fail(),
    });

let user = throttle
    .schedule(async |target| {
        let response = call_the_api(target.metadata()).await?;

        target.sync_state(Window::Minute, response.remaining).reset_in(response.reset).await?;

        Ok(response.user)
    })
    .await?;
```

## Installation

Install only this crate:

```toml
[dependencies]
athenna-throttle = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["throttle"] }
```

To keep the counters in Redis, also enable the feature `redis` of `athenna-cache`, or of
`athenna`.
