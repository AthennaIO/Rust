# athenna-config

> Environment variables and typed configuration.

Part of the [Athenna Framework](https://athenna.io). A section of the configuration is
a struct, read from the environment:

```rust
use athenna_config::prelude::*;

#[section("services.billing")]
pub struct Billing {
    #[env("BILLING_URL", default = "http://localhost:3300")]
    pub url: String,

    #[env("BILLING_API_KEY")]
    pub api_key: Option<Secret<String>>,
}

let url = &Config::get::<Billing>().url;
```

In a test, `Config::set("services.billing.url", "http://localhost:4000")?` changes one
value, and checks its name and its type.

## Installation

Install only this crate:

```toml
[dependencies]
athenna-config = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["config"] }
```
