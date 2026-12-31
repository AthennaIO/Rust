# Hashing

> **TL;DR** `Hash::make()` turns a password into an Argon2id hash and `Hash::check()`
> compares it. The defaults are the ones that OWASP recommends, and nobody can read the
> password back.

- [Introduction](#introduction)
- [Configuration](#configuration)
    - [Hashing in Tests](#hashing-in-tests)
    - [Hashing in Debug Builds](#hashing-in-debug-builds)
- [Basic Usage](#basic-usage)
    - [Hashing Passwords](#hashing-passwords)
    - [Verifying That a Password Matches a Hash](#verifying-that-a-password-matches-a-hash)
    - [Determining if a Password Needs to Be Rehashed](#determining-if-a-password-needs-to-be-rehashed)
- [Saving the Hash](#saving-the-hash)

## Introduction

`Hash` hashes the passwords of your users with Argon2id, the algorithm that OWASP recommends
first. A hash cannot be read again, not even with `APP_KEY`: you may only check if a password
matches it.

Hashing is slow on purpose, so that guessing passwords is slow too. Athenna runs it outside
of the threads that answer requests, and at most one hash per processor at a time, so a
hundred logins at once never use a hundred times the memory. A hash costs what is written in
it, so `Hash::check()` refuses, without checking, a hash that costs more than 8 times your
configuration or the defaults.

## Configuration

The cost of a hash comes from three variables, with the names that Laravel uses. The defaults
are the ones that OWASP recommends:

| Variable | Field of `Hashing` | Default |
| --- | --- | --- |
| `ARGON_MEMORY` | `memory` | `19456` (KiB) |
| `ARGON_TIME` | `time` | `2` |
| `ARGON_THREADS` | `threads` | `1` |

A higher cost makes each guess slower, and each login too. A hash keeps the cost it was made
with, so you may raise it at any time: the old hashes are still checked, and you may
[hash them again](#determining-if-a-password-needs-to-be-rehashed). Never lower it to less
than an eighth of what it was: the old hashes would cost too much to be checked, and every
login would fail as a wrong password.

### Hashing in Tests

With `APP_ENV=test`, passwords are hashed with the lowest cost, so your tests stay fast. You
do not need to configure anything.

> [!WARNING]
> Never use `APP_ENV=test` outside of your tests. The passwords saved there would be hashed
> with the lowest cost, and easy to guess.

### Hashing in Debug Builds

Without optimization, a hash takes about a second, so a login with `cargo run` would be slow.
Add this to the `Cargo.toml` of your project, so Cargo optimizes only the hashing, even in
debug builds:

```toml
[profile.dev.package.argon2]
opt-level = 3

[profile.dev.package.blake2]
opt-level = 3
```

## Basic Usage

### Hashing Passwords

You may hash a password with `Hash::make()`. Each hash has a new random salt, so two users
with the same password get different hashes:

```rust
use athenna::prelude::*;

# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
let hash = Hash::make("my password").await?;

assert!(hash.as_str().starts_with("$argon2id$"));
# Ok(())
# }
```

### Verifying That a Password Matches a Hash

`Hash::check()` checks if a password matches a hash. A hash that is not valid is `false`:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# let hash = Hash::make("my password").await?;
if Hash::check("my password", &hash).await {
    // The password matches...
}
# Ok(())
# }
```

### Determining if a Password Needs to Be Rehashed

`Hash::needs_rehash()` checks if a hash was made with another cost than the one of the
configuration now. During a login, you have the password, so you may hash it again:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# let hash = Hash::make("my password").await?;
if Hash::check("my password", &hash).await {
    if Hash::needs_rehash(&hash) {
        let hash = Hash::make("my password").await?;
        // Save the new hash...
    }

    // Log the user in...
}
# Ok(())
# }
```

## Saving the Hash

A hash is a `PasswordHash`. You save its text with `as_str()`, and read it back from the
database with `PasswordHash::from()`:

```rust
# use athenna::prelude::*;
let saved = String::from("$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$aGFzaA");
let hash = PasswordHash::from(saved);

assert_eq!(format!("{hash:?}"), "PasswordHash(***)");
```

It prints as `***`, and it does not implement `Serialize`, so a JSON answer never includes it
by accident.

> [!NOTE]
> `Hash` comes with `athenna::prelude`, and `#[derive(Hash)]` keeps working, because a derive
> has a name of its own. To implement `std::hash::Hash` by hand, write
> `use std::hash::Hash;`, which hides the one of the prelude in that file:
>
> ```rust
> # use athenna::prelude::*;
> #[derive(Hash, PartialEq, Eq)]
> struct Email(String);
>
> # #[tokio::main(flavor = "current_thread")]
> # async fn main() -> Result<()> {
> let hash = Hash::make("my password").await?;
> # Ok(())
> # }
> ```
