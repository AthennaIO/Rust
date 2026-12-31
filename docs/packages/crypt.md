# crypt

> Encrypt, sign and hash values with the key of the application.

- Crate: `athenna-crypt`
- In Rust: aes-gcm, hkdf, hmac, sha2, subtle and argon2, of RustCrypto
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md)
- Guide: [Encryption](../../crates/crypt/guide/encryption.md) and [Hashing](../../crates/crypt/guide/hashing.md)

## Decisions

It works like Laravel, where the key of the application (`APP_KEY`) encrypts and signs, and never creates random values:

- `Crypt` encrypts and decrypts a text, or any value of serde as JSON, for what has to be read again, such as the token of an API. It is AES-256-GCM only: there is no `APP_CIPHER`, because there is no old data to read.
- `Crypt::purpose("signup").expires_in(time)` encrypts for one purpose, which no other purpose decrypts, and that may expire. Laravel does not have it, and two projects wrote it by hand.
- `Crypt::hmac()` signs a text with `APP_KEY`, with HMAC-SHA256 in hexadecimal, and gives the same result for the same key, so what is saved in the databases keeps matching. `Crypt::verify_hmac()` checks a signature in constant time.
- `Crypt::hmac_with()` signs with another key, `Crypt::equals()` compares two texts in constant time, and `Crypt::sha256()` gives the SHA-256 of a text.
- `Hash` hashes passwords with Argon2id instead of the bcrypt of Laravel, because no project has a hashed password yet. The cost comes from `ARGON_MEMORY`, `ARGON_TIME` and `ARGON_THREADS`, the names of Laravel.
- `Crypt::generate_key()` creates a key as Laravel writes it, `base64:` and 32 bytes. The command `key:generate` comes with `artisan`.
- The keys of `APP_PREVIOUS_KEYS` still decrypt what they encrypted, so the key can be changed without losing data.

## The format

`base64url(version | nonce | AES-256-GCM(expires | value))`, without padding, so it may be part of a URL:

- `version` is one byte, today 1, and it is authenticated too, so another format may come later.
- `nonce` has 12 random bytes of the operating system, new for each value.
- `expires` has 8 bytes inside the encrypted part, the milliseconds since 1970 rounded up, or 0. Without a clock, nothing that expires is accepted.
- The key of each value comes from HKDF-SHA256 with `athenna:crypt:v1:<kind>`, or `athenna:crypt:v1:<kind>:purpose:<name>`, where the kind is `text` or `json`.

## Security

- A key is `base64:` and its bytes, as Laravel writes it, or any text, as the projects have today. It needs 32 bytes.
- A key that is set and cannot be used stops the application when it starts (`CryptProvider`). An empty `APP_KEY` only fails when something is encrypted or signed, because two projects run without one today.
- Each use has a key of its own, created from `APP_KEY` with HKDF-SHA256: the values of the default use and of each purpose never share a key. The only exception is `Crypt::hmac()`, which signs with `APP_KEY` as it is, because its results are saved.
- A changed value, one of another key and one of another purpose give the same `CryptError::Invalid`, with the status 400. The time of a value is only read after its tag proved that it is ours.
- A text and a JSON value have keys of their own, so a text that someone chose, encrypted by `encrypt_string()`, is never decrypted as a struct.
- `Crypt::encrypt()` writes the real value of a `Secret` field, as the store of `Config` does, so it is not lost as `***`.
- `Hash::check()` refuses, without checking, a hash that costs more than 8 times the configuration or the defaults, because the cost of a hash comes from its text.
- The previous keys and the cost of hashing are checked when the application starts, even without `APP_KEY`.
- aes-gcm and argon2 wipe their keys and their memory (`zeroize`). `Secret` and the keys of `Config` live for the whole program.
- Signatures are compared in constant time.
- No error has a key, a value or a password. `PasswordHash` prints as `***` and does not implement `Serialize`.

## Performance and memory

- The keys are read from the configuration on each use, so a test that changes `APP_KEY` sees it at once. Deriving a key costs two HMACs.
- Hashing a password is slow on purpose, so it runs outside the threads that answer requests, and at most one per processor at a time. The place is kept until the hash ends, even when the request gives up. Outside of a tokio runtime it runs in the thread that calls it, without the limit. With `APP_ENV=test` it uses the lowest cost.
- Argon2 without optimization takes about a second. The repository optimizes `argon2` and `blake2` in debug builds, and the guide asks projects to do the same.

## Limits

- The nonce is random, so one key and one purpose encrypt up to about 4 billion values (2^32) before two may share a nonce. A new `APP_KEY` starts the count again.
- The values that two projects encrypted by hand have another format and other keys, so `Crypt::purpose()` does not decrypt them. They expire, or are encrypted again.
- `Crypt::hmac()` needs a key of 32 bytes, like the rest. For a key of another size, `Crypt::hmac_with(key, value)` signs with that key.

## Comes with other packages

- `http`: signed URLs (`url::signed_route` in Laravel), and the keys of cookies and sessions, each one derived from `APP_KEY` with a purpose of its own. The crates of Athenna use `athenna_crypt::framework` (hidden from the docs), whose texts of HKDF never start with `athenna:crypt:`, and whose values may be bound to a context, as the name of a cookie. `framework::sign()` and `framework::verify()` give the HMAC-SHA256 of a use, which every key of `APP_PREVIOUS_KEYS` still verifies, all of them compared so the time does not tell which one matched. `framework::sign_url()` and `framework::check_url()` sign a path with its query and check one as it came, for the routes of `http` and the disks of `storage`, each with a key of its own.
- `database`: a column `Encrypted<T>`, and `PasswordHash` as a column.
- `artisan`: the command `key:generate`, which writes `Crypt::generate_key()` to the `.env` file of the environment.
- `validator`: a field `Password` of a form, which prints as `***`.
