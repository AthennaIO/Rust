# Enums

> **TL;DR** Put `#[derive(Enum)]` on an enum to list its values and to convert it from and
> to the text that JSON and the database use.

- [Introduction](#introduction)
- [Defining Enums](#defining-enums)
- [Naming the Values](#naming-the-values)
    - [Renaming Every Value](#renaming-every-value)
    - [Renaming One Value](#renaming-one-value)
- [Converting From and To Text](#converting-from-and-to-text)
    - [Text That Is Not a Value](#text-that-is-not-a-value)
- [Enums in JSON](#enums-in-json)
- [Listing the Values](#listing-the-values)

## Introduction

The enums of Rust are already great for a fixed list of values, such as the status of an
order. `#[derive(Enum)]` adds only what Rust does not have: the list of the values, and
the conversion from and to text that the database and JSON need:

```rust
use athenna::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Enum)]
pub enum DepositMode {
    Percentage,
    Fixed,
}

assert_eq!(DepositMode::Fixed.as_str(), "fixed");
assert_eq!("percentage".parse(), Ok(DepositMode::Percentage));
assert_eq!(DepositMode::values(), [DepositMode::Percentage, DepositMode::Fixed]);
```

## Defining Enums

Add `#[derive(Enum)]` to an enum whose values carry no data. The enum also needs `Clone`
and `Copy`. It stays a normal Rust enum, so you may write its methods in an `impl`:

```rust
# use athenna::prelude::*;
#[derive(Debug, Clone, Copy, PartialEq, Enum)]
pub enum OrderStatus {
    WaitingPayment,
    Paid,
    Canceled,
}

impl OrderStatus {
    pub fn is_final(self) -> bool {
        self != Self::WaitingPayment
    }
}

assert!(OrderStatus::Paid.is_final());
assert!(!OrderStatus::WaitingPayment.is_final());
```

Some enums do not compile, with a message that says why:

- An enum without any value.
- A value with fields, such as `Paid(u32)`.
- Two values with the same text.

## Naming the Values

Each value has a text. It is what goes to JSON, to your logs and to the database. By
default, it is the name of the value in `snake_case`:

```rust
# use athenna::prelude::*;
#[derive(Debug, Clone, Copy, PartialEq, Enum)]
pub enum OrderStatus {
    WaitingPayment,
    Paid,
}

assert_eq!(OrderStatus::WaitingPayment.as_str(), "waiting_payment");
```

> [!WARNING]
> Once your rows are saved, the text of a value must not change. Renaming a value in the
> code changes its text too, unless you fix it with `#[value("...")]`.

### Renaming Every Value

You may choose another case for every value with `#[values(rename_all = "...")]`. It uses
the same names as serde:

```rust
# use athenna::prelude::*;
#[derive(Debug, Clone, Copy, PartialEq, Enum)]
#[values(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Frequency {
    Daily,
    EveryTwoWeeks,
}

assert_eq!(Frequency::EveryTwoWeeks.as_str(), "EVERY_TWO_WEEKS");
```

| Case | `WaitingPayment` becomes |
| --- | --- |
| `snake_case` | `waiting_payment`, the default |
| `lowercase` | `waitingpayment` |
| `UPPERCASE` | `WAITINGPAYMENT` |
| `PascalCase` | `WaitingPayment` |
| `camelCase` | `waitingPayment` |
| `SCREAMING_SNAKE_CASE` | `WAITING_PAYMENT` |
| `kebab-case` | `waiting-payment` |
| `SCREAMING-KEBAB-CASE` | `WAITING-PAYMENT` |

### Renaming One Value

You may give one value a text of its own with `#[value("...")]`. It may be any text, such
as the name of an event of another service:

```rust
# use athenna::prelude::*;
#[derive(Debug, Clone, Copy, PartialEq, Enum)]
pub enum Event {
    MessageSent,
    #[value("messages.upsert")]
    Upsert,
}

assert_eq!(Event::MessageSent.as_str(), "message_sent");
assert_eq!(Event::Upsert.as_str(), "messages.upsert");
```

## Converting From and To Text

`as_str()` and `to_string()` give the text of a value, and `parse()` reads it back:

```rust
# use athenna::prelude::*;
#[derive(Debug, Clone, Copy, PartialEq, Enum)]
pub enum OrderStatus {
    WaitingPayment,
    Paid,
}

assert_eq!(OrderStatus::Paid.as_str(), "paid");
assert_eq!(OrderStatus::Paid.to_string(), "paid");
assert_eq!("waiting_payment".parse(), Ok(OrderStatus::WaitingPayment));
```

The text works in `format!()` like any other text, with alignment too:

```rust
# use athenna::prelude::*;
# #[derive(Debug, Clone, Copy, PartialEq, Enum)]
# pub enum OrderStatus {
#     WaitingPayment,
#     Paid,
# }
assert_eq!(format!("{:<6}|", OrderStatus::Paid), "paid  |");
```

### Text That Is Not a Value

When the text is not one of the values, `parse()` fails with an error that lists the ones
it accepts. With `?`, it becomes an `Exception` with a help text:

```rust
# use athenna::prelude::*;
#[derive(Debug, Clone, Copy, PartialEq, Enum)]
pub enum OrderStatus {
    WaitingPayment,
    Paid,
}

let error = "PAID".parse::<OrderStatus>().unwrap_err();

assert_eq!(error.to_string(), "`PAID` is not one of: waiting_payment, paid");

let exception = Exception::from(error);

assert_eq!(exception.code, "E_COMMON_UNKNOWN_VALUE");
assert_eq!(exception.help.as_deref(), Some("Use one of: waiting_payment, paid."));
```

Its status is 500. When the text comes from who uses your application, choose another
status with `with_status()`, as explained in
[Adding Context](errors.md#adding-context):

```rust
# use athenna::prelude::*;
# #[derive(Debug, Clone, Copy, PartialEq, Enum)]
# pub enum OrderStatus {
#     WaitingPayment,
#     Paid,
# }
fn read_status(text: &str) -> Result<OrderStatus> {
    text.parse::<OrderStatus>().with_status(422)
}

assert_eq!(read_status("PAID").unwrap_err().status, 422);
```

## Enums in JSON

An enum becomes JSON with its text, and only its text is read back. A text that is not a
value fails, and the error lists the values it accepts:

```rust
# use athenna::prelude::*;
#[derive(Debug, Clone, Copy, PartialEq, Enum)]
pub enum OrderStatus {
    WaitingPayment,
    Paid,
}

assert_eq!(json!({ "status": OrderStatus::Paid }), json!({ "status": "paid" }));
assert_eq!(Json::parse(r#""waiting_payment""#), Some(OrderStatus::WaitingPayment));
assert_eq!(Json::parse::<OrderStatus>(r#""WaitingPayment""#), None);
```

So a struct with `#[derive(Serialize, Deserialize)]` of serde may have an enum in its
fields, with no extra code.

## Listing the Values

These methods list the values, such as the options of a form:

```rust
# use athenna::prelude::*;
#[derive(Debug, Clone, Copy, PartialEq, Enum)]
pub enum OrderStatus {
    WaitingPayment,
    Paid,
}

assert_eq!(OrderStatus::values(), [OrderStatus::WaitingPayment, OrderStatus::Paid]);
assert_eq!(OrderStatus::keys(), ["WaitingPayment", "Paid"]);
assert_eq!(OrderStatus::entries()[1], ("Paid", OrderStatus::Paid));
```

| Method | Returns |
| --- | --- |
| `as_str()` | The text of the value, as in `"waiting_payment"` |
| `values()` | Every value, in the order they were written |
| `keys()` | The name of every value in the code, as in `"WaitingPayment"` |
| `entries()` | Every name together with its value |
| `random_value()` | One of the values by chance, useful in the factories of your tests |
| `random_key()` | One of the names by chance |
| `VALUES` | The same list as `values()`, as a constant |
| `KEYS` | The same list as `keys()`, as a constant |

They come from the trait `Enum`, which the prelude brings.
