# athenna-storage

> One API for local and S3 files.

Part of the [Athenna Framework](https://athenna.io). `Storage::disk()` gives a disk of the
configuration, with its driver: `fs`, a folder of the server, `s3`, a bucket of S3, R2 or
MinIO, with the feature `s3`, or `fake`, in memory, for the tests. The options of an action
come after it, and `.await` runs it. No key reaches a file outside its disk.

```rust
use athenna_storage::prelude::*;

let disk = Storage::disk("s3")?;

disk.put("users/1.json", "{}").metadata("owner", "7").await?;

let json = disk.get("users/1.json").await?;
let upload = disk.get_signed_url("videos/1.mp4").method(SignedUrlMethod::Put).await?;
```

## Installation

Install only this crate:

```toml
[dependencies]
athenna-storage = { version = "0.1", features = ["s3"] }
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["storage", "s3"] }
```
