# athenna-ioc

> Service container, dependency injection and service providers.

Part of the [Athenna Framework](https://athenna.io). A service is a struct with `#[service]`,
and other services receive it in a field `Inject<T>`:

```rust
use athenna::prelude::*;

#[service]
struct Users;

#[service]
impl Users {
    async fn find(&self, id: u32) -> Result<String> {
        Ok(format!("user {id}"))
    }
}

#[service]
struct Greeter {
    users: Inject<Users>,

    #[value("app.name")]
    app_name: String,
}

// In a test, with the feature `test`.
let find = Users::mock().find().resolve("Ana".to_string());

find.assert_called_once_with(7);
```

Read the guide: [Service Container](guide/container.md),
[Service Providers](guide/providers.md) and [Facades](guide/facades.md).

## Installation

Install only this crate:

```toml
[dependencies]
athenna-ioc = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["ioc"] }
```

To replace methods in your tests, add `athenna-test`, or the feature `test`, only to them:

```toml
[dev-dependencies]
athenna-framework = { version = "0.1", features = ["ioc", "test"] }
```

Installed alone, `athenna-ioc` has the feature `testing`, which `athenna-test` turns on.
