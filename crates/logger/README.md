# athenna-logger

> Logs to the terminal, files and external services.

Part of the [Athenna Framework](https://athenna.io). `Log` writes in the channels of the
configuration, each with a driver, as `console`, `file` or `slack`, and a formatter, as
`json`. The values of fields such as `password` and `token` are always written as `***`,
and a log never waits for a file or the network.

```rust
use athenna_logger::prelude::*;
use serde_json::json;

Log::info("Order shipped");
Log::error(json!({ "msg": "The payment failed", "order": 7 }));

let log = Log::create(json!({ "namespace": "Orders" }));

log.success("Order shipped");
```

## Installation

Install only this crate:

```toml
[dependencies]
athenna-logger = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["logger"] }
```

The features `otel`, `slack`, `discord` and `telegram` add their drivers.
