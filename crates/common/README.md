# athenna-common

> Helpers shared by every Athenna crate.

Part of the [Athenna Framework](https://athenna.io). In progress: `Str`, `Is`, `Number`, `Exception`, `Enum`, `Secret`, `Time`, `sleep()`, `Timeout`, `Retry`, `concurrently`, `Json`, `ObjectBuilder`, `Parser`, `Clean`, `Filters`, the pagination, `List`, `Path`, `File`, `Folder`, `Exec`, `Color`, `HttpClient`, `Url` and `Route` are ready.

## Installation

Install only this crate:

```toml
[dependencies]
athenna-common = "0.1"
thiserror = "2" # only to use `#[derive(Error)]`
```

Three groups of helpers need a larger library, so they are features:

```toml
athenna-common = { version = "0.1", features = ["csv", "yaml", "http-client"] }
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["common"] }
```
