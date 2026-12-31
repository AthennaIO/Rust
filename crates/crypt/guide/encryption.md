# Encryption

> **TL;DR** `Crypt::encrypt_string()` protects a value that you need to read again, with
> AES-256-GCM and your `APP_KEY`. A value that someone changed is refused. For passwords,
> use hashing instead.

- [Introduction](#introduction)
- [Configuration](#configuration)
    - [Rotating the Key](#rotating-the-key)
- [Encrypting Values](#encrypting-values)
    - [Encrypting Structs](#encrypting-structs)
    - [Purposes and Expiration](#purposes-and-expiration)
- [Signing Values](#signing-values)
    - [Signatures of Other Services](#signatures-of-other-services)
    - [Comparing in Constant Time](#comparing-in-constant-time)
    - [SHA-256](#sha-256)

## Introduction

`Crypt` encrypts and decrypts values with AES-256-GCM, using the key of your application.
Each value is also signed, so a value that someone changed is refused, never decrypted to
something else. Use it for what you need to read again, such as the token of an API that you
save in the database.

For passwords, which nobody should read again, use [Hashing](hashing.md) instead.

## Configuration

`Crypt` uses the `APP_KEY` variable of your `.env` file. It may be a key of Laravel, written
as `base64:` and 32 random bytes, or any text of at least 32 bytes. The
[`key:generate`](../../artisan/guide/console.md#generating-the-application-key) command
writes a new one to your `.env` file, or to the file of your environment when it exists,
and creates `.env` from `.env.example` when it is missing:

```shell
cargo artisan key:generate
```

You may also create a new key in your code with `Crypt::generate_key()`:

```rust
use athenna::prelude::*;

let key = Crypt::generate_key()?;

assert!(key.expose().starts_with("base64:"));
# Ok::<(), CryptError>(())
```

When `APP_KEY` is set but cannot be used, such as a key that is too short, the application
does not start. An empty `APP_KEY` only fails when something is encrypted or signed, with
`CryptError::MissingKey`, so an application that never does it does not need one.

> [!WARNING]
> Never commit your `APP_KEY`. Whoever has it may decrypt every value of your application,
> and create values that it accepts.

### Rotating the Key

When you change the key, the values encrypted with the old one would stop working. To
avoid it, list the old keys in `APP_PREVIOUS_KEYS`, separated by commas:

```ini
APP_KEY="base64:QW5vdGhlcktleUZvclRoZVRlc3RzV2l0aDMyQnl0ZXM="
APP_PREVIOUS_KEYS="base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE="
```

To change the key, copy the current one to `APP_PREVIOUS_KEYS`, then run
`key:generate --force`: without `--force`, the command refuses to replace a key that is
already set. When an old key of text has a comma, write the list in JSON instead, as
`APP_PREVIOUS_KEYS='["an,old,key"]'`. Athenna always encrypts with `APP_KEY`. To decrypt, it
tries `APP_KEY` first, and then each previous key:

```rust
# use athenna::prelude::*;
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
let old = Crypt::encrypt_string("secret")?;

Env::set("APP_KEY", "base64:QW5vdGhlcktleUZvclRoZVRlc3RzV2l0aDMyQnl0ZXM=");
Env::set("APP_PREVIOUS_KEYS", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
Config::clear();

assert_eq!(Crypt::decrypt_string(&old)?, "secret");
# Ok::<(), CryptError>(())
```

## Encrypting Values

You may encrypt a text with `Crypt::encrypt_string()`, and decrypt it with
`Crypt::decrypt_string()`:

```rust
# use athenna::prelude::*;
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
let token = Crypt::encrypt_string("the token of an API")?;

assert_eq!(Crypt::decrypt_string(&token)?, "the token of an API");
# Ok::<(), CryptError>(())
```

The encrypted text only has letters, numbers, `-` and `_`, so it may be part of a URL. Each
call gives another text, even for the same value, so two encrypted values never show that
they are the same.

A text that was changed, even by a space around it, that was not encrypted by your
application, or that was encrypted with a key you no longer have, gives `CryptError::Invalid`. It is the same error for every
case, so it says nothing to whoever sent it, and it has the status 400:

```rust
# use athenna::prelude::*;
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
let Ok(token) = Crypt::decrypt_string("a text from a request") else {
    // Ask for a new one...
    return Ok(());
};
# Ok::<(), CryptError>(())
```

### Encrypting Structs

`Crypt::encrypt()` encrypts any value that serde writes, as JSON. `Crypt::decrypt()` reads it
back to the type you ask for:

```rust
# use athenna::prelude::*;
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
#[derive(serde::Serialize, serde::Deserialize)]
struct Login {
    user: u32,
    name: String,
}

let token = Crypt::encrypt(&Login { user: 10, name: "Ana Lima".into() })?;
let login: Login = Crypt::decrypt(&token)?;

assert_eq!(login.name, "Ana Lima");
# Ok::<(), CryptError>(())
```

A `Secret` field is encrypted with its real value, and it is a `Secret` again when
decrypted. A text of `Crypt::encrypt_string()` is never decrypted by `Crypt::decrypt()`, nor
the opposite, because each kind has a key of its own: a text that someone chose, such as the
token of an API, never becomes your struct. When the decrypted value has another shape than
the type, you get `CryptError::Json`, with the status 500, because the value was yours and the
code asked for the wrong type.

### Purposes and Expiration

A value encrypted for one purpose is only decrypted by the same purpose. A ticket of a sign
up is never accepted as the link of an invite, even though both come from your application,
because each purpose has a key of its own. You may also make a value expire:

```rust
# use athenna::prelude::*;
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
let ticket = Crypt::purpose("signup")
    .expires_in(30.minutes())
    .encrypt(&("ana@example.com", 7))?;

let (email, team): (String, u32) = Crypt::purpose("signup").decrypt(&ticket)?;

assert_eq!(email, "ana@example.com");
assert!(Crypt::purpose("invite").decrypt::<(String, u32)>(&ticket).is_err());
# Ok::<(), CryptError>(())
```

After its time, the value gives `CryptError::Expired`, with the status 400. The time is
inside the encrypted value, so nobody can change it, and `expires_in()` only counts when
encrypting: when decrypting, the time of the value counts.

## Signing Values

Sometimes you need to find a value without saving it, such as a code that you sent by email.
You may save its signature instead, with `Crypt::hmac()`, and check what the user typed with
`Crypt::verify_hmac()`:

```rust
# use athenna::prelude::*;
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
let saved = Crypt::hmac("482910")?;

assert!(Crypt::verify_hmac(&saved, "482910")?);
assert!(!Crypt::verify_hmac(&saved, "482911")?);
# Ok::<(), CryptError>(())
```

`Crypt::hmac()` is HMAC-SHA256 of the value, in hexadecimal, with the text of `APP_KEY` as
its key. The text is used as it is written, so a key with `base64:` is not decoded first.
For a prefix, write it before the signature:

```rust
# use athenna::prelude::*;
# Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
let token = format!("token_{}", Crypt::hmac("a value")?);
# Ok::<(), CryptError>(())
```

> [!NOTE]
> A signature has no key of its own: it uses `APP_KEY` as it is. Changing
> `APP_KEY` changes every signature, and `APP_PREVIOUS_KEYS` does not help here.

### Signatures of Other Services

A service that calls your application, such as a webhook, usually signs the body with a
secret that it gave you. You may check it with `Crypt::hmac_with()`:

```rust
# use athenna::prelude::*;
let body = r#"{"event":"paid"}"#;
let received = Crypt::hmac_with("the secret of the webhook", body);

assert!(Crypt::equals(&received, Crypt::hmac_with("the secret of the webhook", body)));
```

### Comparing in Constant Time

Never compare a signature or a token with `==`. It stops at the first character that
differs, so the time of the answer shows how much of a guess is right. `Crypt::equals()`
always takes the same time for texts of the same size:

```rust
# use athenna::prelude::*;
assert!(Crypt::equals("a1b2c3", "a1b2c3"));
assert!(!Crypt::equals("a1b2c3", "a1b2c4"));
```

### SHA-256

`Crypt::sha256()` gives the SHA-256 of a text, in hexadecimal, such as to compare files, or
to send an email that a service asks hashed. It has no key, so never use it for passwords:

```rust
# use athenna::prelude::*;
assert_eq!(
    Crypt::sha256("ana@example.com"),
    "8e43ca37701228e74983efdbd0cff5c16b3b1e5d4e29a7c05626d4d25a018e11"
);
```
