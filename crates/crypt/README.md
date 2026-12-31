# athenna-crypt

> Encrypt, sign and hash values with the key of the application.

Part of the [Athenna Framework](https://athenna.io). `Crypt` encrypts and signs with the key
of the application, `APP_KEY`, and `Hash` hashes passwords with Argon2id:

```rust
use athenna::prelude::*;

let token = Crypt::encrypt_string("the token of an API")?;
let ticket = Crypt::purpose("signup").expires_in(30.minutes()).encrypt(&user_id)?;
let code = Crypt::hmac("482910")?; // HMAC-SHA256 with the text of `APP_KEY`, in hex

let hash = Hash::make(&password).await?;

if Hash::check(&password, &hash).await {
    // ...
}
```

Read the guide: [Encryption](guide/encryption.md) and [Hashing](guide/hashing.md).

## Installation

Install only this crate:

```toml
[dependencies]
athenna-crypt = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["crypt"] }
```

Hashing takes about a second without optimization, so optimize it in debug builds:

```toml
[profile.dev.package.argon2]
opt-level = 3

[profile.dev.package.blake2]
opt-level = 3
```
