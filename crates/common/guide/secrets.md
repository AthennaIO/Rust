# Secrets

> **TL;DR** Wrap a password or a key in `Secret` and it is written as `***` in logs,
> errors and JSON. Only `expose()` gives the real value, so one search finds every place
> that reads it.

- [Introduction](#introduction)
- [Creating Secrets](#creating-secrets)
- [Reading the Value](#reading-the-value)
- [Where Secrets Are Hidden](#where-secrets-are-hidden)
- [Secrets in the Configuration](#secrets-in-the-configuration)
- [Saving Secrets](#saving-secrets)

## Introduction

Your application holds values that must never appear in a log, such as a password or the
key of an API. One `println!("{config:?}")` is enough to leak them. `Secret` wraps such a
value, and writes it as `***` everywhere:

```rust
use athenna::prelude::*;

#[derive(Debug)]
struct Payment {
    order: u32,
    api_key: Secret<String>,
}

let payment = Payment { order: 10, api_key: Secret::from("sk_test_123") };

assert_eq!(format!("{payment:?}"), "Payment { order: 10, api_key: *** }");
assert_eq!(payment.api_key.expose(), "sk_test_123");
```

## Creating Secrets

You may protect a value of any type with `Secret::new()`. A text may also use
`Secret::from()`, which gives a `Secret<String>`:

```rust
# use athenna::prelude::*;
let pin = Secret::new(1234);
let key = Secret::from("sk_test_123");
let token = Secret::from(String::from("abc"));

assert_eq!(*pin.expose(), 1234);
assert_eq!(key.expose(), "sk_test_123");
assert_eq!(token.expose(), "abc");
```

A `Secret` may be cloned when its value may be cloned. `Secret::default()` protects the
default of its type, such as an empty `String`.

## Reading the Value

`expose()` gives the real value. Call it only at the moment you use the value, such as
when you write a header. A search for `expose` then finds every place that reads a
secret:

```rust
# use athenna::prelude::*;
let key = Secret::from("sk_test_123");
let header = format!("Bearer {}", key.expose());

assert_eq!(header, "Bearer sk_test_123");
```

## Where Secrets Are Hidden

A `Secret` is written as `***` with `{}`, with `{:?}` and in JSON. So it is also hidden
inside a struct, an error or a log:

```rust
# use athenna::prelude::*;
let key = Secret::from("sk_test_123");

assert_eq!(key.to_string(), "***");
assert_eq!(format!("{key:?}"), "***");
assert_eq!(json!({ "key": key }), json!({ "key": "***" }));
```

A `Secret` has no `==`. To compare two of them, compare the values of `expose()`.

## Secrets in the Configuration

A `Secret` may be read from JSON, or from any format of serde. This is how a section of the
configuration has a password or a key:

```rust
# use athenna::prelude::*;
let key: Option<Secret<String>> = Json::parse(r#""sk_test_123""#);

assert_eq!(key.as_ref().map(|key| key.expose().as_str()), Some("sk_test_123"));
```

To read one from an environment variable, see
[Secrets](../../config/guide/configuration.md#secrets) in the configuration.

## Saving Secrets

A `Secret` is written as `***` in JSON too, so saving it keeps only `***`:

```rust
# use athenna::prelude::*;
let saved = json!(Secret::from("sk_test_123")).to_string();

assert_eq!(saved, r#""***""#);
```

> [!WARNING]
> Don't save a `Secret` to read it later, in a cache or a queue for example: the value is
> lost. Encrypt the value instead.
