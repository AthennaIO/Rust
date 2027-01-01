# Validation

> **TL;DR** Put `#[derive(Validate)]` and rules on a struct and call `validate()`. You
> receive the struct, or every problem at once with the path of its field. A rule that
> does not fit the type of the field does not compile.

- [Introduction](#introduction)
- [Defining the Input](#defining-the-input)
    - [Types of Fields](#types-of-fields)
    - [Names of Fields](#names-of-fields)
- [Validating Data](#validating-data)
    - [Validation Errors](#validation-errors)
- [Optional Fields](#optional-fields)
    - [Default Values](#default-values)
    - [Fields That May Be Left Out](#fields-that-may-be-left-out)
- [Transforming Values](#transforming-values)
- [Stopping on the First Failure](#stopping-on-the-first-failure)
- [Available Rules](#available-rules)
    - [Text](#text)
    - [Formats](#formats)
    - [Choices](#choices)
    - [Numbers](#numbers)
    - [Lists and Maps](#lists-and-maps)
    - [Other Fields](#other-fields)
    - [Conditional Rules](#conditional-rules)
- [Nested Objects](#nested-objects)
- [Unknown Fields](#unknown-fields)
- [Custom Messages](#custom-messages)
- [Custom Rules](#custom-rules)
    - [Rules of the Whole Struct](#rules-of-the-whole-struct)
    - [Rules That Cannot Run](#rules-that-cannot-run)
- [Creating Errors by Hand](#creating-errors-by-hand)
- [Passwords](#passwords)
- [JSON Schema](#json-schema)
    - [Describing Responses](#describing-responses)

## Introduction

Validation lets you check the data your application receives before you use it. A sign-up
form should arrive with an email address, and a client should not be able to order `-3` of
a product. With Athenna, you describe the data you expect as a Rust struct and put rules on
its fields. You only receive the struct once the data passes every rule. If it does not, you
receive every problem at once, each with the path of its field:

```rust
use athenna::prelude::*;

#[derive(Debug, Validate)]
pub struct CreateUser {
    #[validate(trim, min_length(2), max_length(60))]
    pub name: String,

    #[validate(email)]
    pub email: String,

    #[validate(min(18))]
    pub age: Option<u8>,
}

# tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
let user = CreateUser::validate(json!({ "name": " Ana ", "email": "ana@example.com" })).await?;

assert_eq!(user.name, "Ana");
assert_eq!(user.age, None);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The same struct also describes itself with a [JSON Schema](#json-schema), so the
documentation of your API shows the rules that it checks.

## Defining the Input

### Types of Fields

The type of each field says what the field accepts, so most fields need no rule at all:

| Type | Accepts |
| --- | --- |
| `String` | A text. |
| `u8`, `i32`, `u64`, `f64`... | A number, or a text with only a number, as `"42"`. A number out of the range of the type fails with `min` or `max`. |
| `bool` | `true`, `1`, `"1"`, `"true"` and `"on"`, or `false`, `0`, `"0"` and `"false"`. |
| An enum with `#[derive(Enum)]` | One of its values, as `"pro"`. |
| `Uuid` | A UUID in text. |
| `Password` | A text that never shows in the logs. See [Passwords](#passwords). |
| `Vec<T>` | A list, and each item as `T`. |
| `HashMap<String, T>`, `BTreeMap<String, T>` | An object with any keys, and each value as `T`. |
| `Value` | Any JSON. |
| A struct with `#[derive(Validate)]` | An object, with the rules of that struct. |
| `Option<T>` | `T`, `null` or nothing. See [Optional Fields](#optional-fields). |

A text such as `""` or `" "` is not a number, and neither is `true`. Any other type that
serde reads, as a tuple or a type of your own, also works: when it does not read, the field
fails with the rule `invalid`.

Write the type of a list in the field, as `Vec<Address>`. A list of structs behind a type
alias, as `type Addresses = Vec<Address>`, does not compile.

### Names of Fields

The name of a field in JSON is its name in Rust. To change it, use the attributes of serde,
on the struct or on one field:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
#[serde(rename_all = "camelCase")]
pub struct CreatePost {
    pub tag_ids: Vec<Uuid>, // `tagIds` in JSON

    #[serde(rename = "body")]
    pub content: String,
}
```

## Validating Data

`validate()` reads a JSON value and returns the struct, or every problem found:

```rust
# use athenna::prelude::*;
# #[derive(Debug, Validate)]
# pub struct CreateUser {
#     #[validate(trim, min_length(2))]
#     pub name: String,
#     #[validate(email)]
#     pub email: String,
# }
# tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
let error = CreateUser::validate(json!({ "name": "A", "email": 7 })).await.unwrap_err();

assert_eq!(error.status, 422);
assert_eq!(error.details.len(), 2);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Validation Errors

A failure is an `Exception` with the status `422`, the code `E_VALIDATION_ERROR`, the message
`Validation failure` and one detail for each problem:

```json
{
  "status": 422,
  "code": "E_VALIDATION_ERROR",
  "name": "ValidationError",
  "message": "Validation failure",
  "details": [
    { "message": "The name field must have at least 2 characters", "rule": "min_length", "field": "name", "meta": { "min": 2 } },
    { "message": "The 1 field must be a valid UUID", "rule": "uuid", "field": "tag_ids.1", "index": 1 }
  ]
}
```

The `field` is the path of the field, with the position of the items of the lists. The
`index` is there when the field is an item of a list, and the `meta` when the rule has
values, as the `min` of `min_length`. An error keeps the first 100 problems.

A form of a page that fails on a route with a session goes back to the page instead, with
its errors and what the user typed: see
[Validation Errors and Old Input](../../http/guide/session.md#validation-errors-and-old-input).

## Optional Fields

An `Option<T>` may be missing or `null`, and is `None` then. Add `nullable` when the field
must come, but may be `null`:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct UpdateProfile {
    pub bio: Option<String>, // missing, `null` or a text

    #[validate(nullable)]
    pub phone: Option<String>, // `null` or a text, but it must come
}
```

The rules of an `Option` only run when the field has a value.

### Default Values

A field may have a default for when it is missing. `default = ...` gives a value, and
`default` alone uses the `Default` of its type:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct Search {
    #[validate(default = "pt-BR")]
    pub locale: String,

    #[validate(default)]
    pub page: u32, // 0
}
```

A default fills a missing field. A field sent as `null` still fails with `required`.

### Fields That May Be Left Out

To change only some fields, as in a `PATCH`, use `Sometimes<T>`. It tells a field that did
not come from a field sent as `null`:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct UpdateUser {
    pub name: Sometimes<String>,
    pub phone: Sometimes<Option<String>>,
}

# tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
let update = UpdateUser::validate(json!({ "phone": null })).await?;

assert_eq!(update.name, Sometimes::Missing); // leave the name as it is
assert_eq!(update.phone, Sometimes::Present(None)); // clear the phone
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

With a type that is not an `Option`, as `Sometimes<String>`, `null` is also `Missing`.

## Transforming Values

Some rules change the value instead of checking it. They run in the order written, together
with the other rules:

| Rule | Does |
| --- | --- |
| `trim` | Removes the spaces at the start and at the end. |
| `to_lower_case` | Writes in lower case. |
| `to_upper_case` | Writes in upper case. |
| `to_camel_case` | Writes in `camelCase`. |
| `escape` | Replaces the characters of HTML by their entities, as `<` by `&lt;`. |

To change the JSON of a field before any rule, give a function to `parse`:

```rust
# use athenna::prelude::*;
fn digits(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(text.chars().filter(char::is_ascii_digit).collect()),
        other => other,
    }
}

#[derive(Debug, Validate)]
pub struct Contact {
    #[validate(parse = digits, fixed_length(11))]
    pub phone: String,
}

# tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
let contact = Contact::validate(json!({ "phone": "(11) 98765-4321" })).await?;

assert_eq!(contact.phone, "11987654321");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Stopping on the First Failure

A field stops on its first failed rule, so `min_length` and `email` do not both fail for the
same text. To report every rule that fails, use `bail(false)`:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct Login {
    #[validate(bail(false), min_length(10), email)]
    pub email: String,
}
```

Other fields always run: a failure in one field never hides the problems of another.

## Available Rules

A rule that does not fit the type of its field, as `email` on a number, does not compile.

### Text

| Rule | The text |
| --- | --- |
| `min_length(2)` | Has at least 2 characters. |
| `max_length(60)` | Has at most 60 characters. |
| `fixed_length(11)` | Has exactly 11 characters. |
| `starts_with("+55")` | Starts with `+55`. |
| `ends_with(".com")` | Ends with `.com`. |
| `alpha` | Has only letters, of any language. |
| `alpha_numeric` | Has only letters and numbers. |
| `ascii` | Has only ASCII characters. |

`alpha` and `alpha_numeric` also accept the options `allow_spaces`, `allow_dashes` and
`allow_underscores`, as `alpha(allow_spaces, allow_dashes)`. The size of a text counts its
characters, so `"Ação"` has 4.

### Formats

| Rule | The text is |
| --- | --- |
| `email` | An email address. |
| `url` | A URL with `http`, `https` or `ftp`, as `https://example.com`, or with no scheme, as `example.com`. |
| `uuid` | A UUID. `uuid(4)` or `uuid(4, 7)` also checks the version. |
| `ip_address` | An IP address. `ip_address(4)` or `ip_address(6)` checks the version. |
| `hex_code` | A color, as `#ff0000`. |
| `jwt` | A JSON Web Token. |
| `coordinates` | A latitude and a longitude, as `-23.55,-46.63`. |
| `regex("^[a-z-]+$")` | Found by the pattern. |

The pattern of `regex` is checked when your project compiles, and it runs in linear time,
so no text can make it slow. `\d`, `\w` and `\s` find the characters of any language:
write `[0-9]` for only `0` to `9`. Lookarounds, as `(?=...)`, and backreferences, as `\1`,
do not compile.

### Choices

| Rule | The value |
| --- | --- |
| `in(["admin", "user"])` | Is one of the choices. |
| `not_in(["root"])` | Is none of the choices. |
| `literal("yes")` | Is exactly this value. |
| `accepted` | Is `true`, as a checkbox of terms. |

The choices may also be a constant, as `in(ROLES)`. For a fixed list of values, an enum with
`#[derive(Enum)]` is often clearer.

### Numbers

| Rule | The number is |
| --- | --- |
| `min(18)` | At least 18. |
| `max(120)` | At most 120. |
| `range(1, 10)` | From 1 to 10. |
| `positive` | More than zero. |
| `negative` | Less than zero. |
| `decimal(2)` | With 2 decimal places. `decimal(0, 2)` accepts from 0 to 2. |
| `without_decimals` | Whole. |

### Lists and Maps

`min_length`, `max_length` and `fixed_length` count the items of a `Vec` or the keys of a
map. To check the items themselves, put their rules in `each(...)`:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct CreatePost {
    #[validate(max_length(5), each(trim, min_length(2)))]
    pub tags: Vec<String>,
}
```

| Rule | The list |
| --- | --- |
| `not_empty` | Has at least one item. |
| `distinct` | Has no repeated items. `distinct("id")` compares the field `id` of objects. |
| `compact` | Loses its `null` and empty items before the other rules. |

### Other Fields

| Rule | The field is |
| --- | --- |
| `confirmed` | Equal to `<name>_confirmation`, as `password_confirmation`, or `passwordConfirmation` in a struct with `rename_all = "camelCase"`. `confirmed("repeat")` names another field. |
| `same_as("email")` | Equal to the field `email`. |
| `not_same_as("email")` | Different from the field `email`. |

### Files

A field of a form with files, `multipart/form-data`, may be an `UploadedFile` of `http`. Use `Option<UploadedFile>` for a file the user may leave out, and `Vec<UploadedFile>` for an input named `photos[]`, whose rules check every file. One file sent as `photos`, without `[]`, is a list of one:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct UpdateProfile {
    #[validate(min_length(2))]
    pub name: String,
    #[validate(image, max_kilobytes(2048))]
    pub avatar: UploadedFile,
    #[validate(mimes("pdf", "image/*"), max_kilobytes(10240))]
    pub resume: Option<UploadedFile>,
}
```

| Rule | The field is |
| --- | --- |
| `file` | An uploaded file. |
| `image` | A JPEG, PNG, GIF, BMP or WebP image. |
| `mimes("pdf", "video/*")` | A file of one of these types, by its extension (`pdf`) or its type (`video/*` for any video). |
| `extensions("csv")` | A file whose name ends with one of these extensions. |
| `min_kilobytes(10)` | A file of at least 10 kilobytes. |
| `max_kilobytes(2048)` | A file of at most 2,048 kilobytes. |

`image` and `mimes` read the first bytes of the file, never the name the user gave it, so a text file named `photo.png` fails `image`. An SVG fails `image` too, because it may carry a script. A text format, as CSV, has nothing in its bytes that tells it, so `mimes("csv")` refuses every CSV: check it with `extensions("csv")`, which only reads the end of its name.

### Conditional Rules

These rules make an `Option` required, depending on the other fields of the same object:

| Rule | Required when |
| --- | --- |
| `required_when("method", "=", "delivery")` | The field `method` is `delivery`. The operators are `=`, `!=`, `in`, `not_in`, `>`, `<`, `>=` and `<=`. |
| `required_if_exists("phone")` | The field `phone` came. A list, as `["phone", "email"]`, requires all of them. |
| `required_if_any_exists(["phone", "email"])` | One of the fields came. |
| `required_if_missing("email")` | The field `email` did not come. |
| `required_if_any_missing(["phone", "email"])` | One of the fields did not come. |

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct Shipping {
    pub method: String,

    #[validate(required_when("method", "=", "delivery"))]
    pub address: Option<String>,
}
```

## Nested Objects

A field may be another struct with `#[derive(Validate)]`, and its problems have the path of
the field, as `address.city`:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct Address {
    #[validate(min_length(2))]
    pub city: String,
}

#[derive(Debug, Validate)]
pub struct CreateCustomer {
    pub address: Address,
    pub other_addresses: Vec<Address>,
}
```

To reuse fields without nesting them, use `flatten`. The fields of the inner struct are read
from the same object:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct Pagination {
    #[validate(default = 1)]
    pub page: u32,
}

#[derive(Debug, Validate)]
pub struct ListUsers {
    pub search: Option<String>,

    #[validate(flatten)]
    pub pagination: Pagination,
}
```

## Unknown Fields

The fields that the struct does not have are ignored. To refuse them, use
`deny_unknown_fields`, and each one fails with the rule `unknown`. To keep them, give a map
to a field with `unknown`:

```rust
# use athenna::prelude::*;
use std::collections::HashMap;

#[derive(Debug, Validate)]
#[validate(deny_unknown_fields)]
pub struct Login {
    pub email: String,
}

#[derive(Debug, Validate)]
pub struct Event {
    pub name: String,

    #[validate(unknown)]
    pub properties: HashMap<String, Value>,
}
```

## Custom Messages

Each rule has a message in English, with `{{ field }}` for the name of the field. To change
them, add the section `validator` to your config. The key is the `rule` of the error, or the
path of a field and the rule, as `email.required`. A list may use `*` for its positions, as
`items.*.name.required`. The most precise key wins:

```rust standalone_crate
use athenna::prelude::*;

#[config]
fn validator() -> ValidatorConfig {
    ValidatorConfig {
        messages: ValidatorConfig::messages([
            ("required", "Fill in the {{ field }}"),
            ("email.required", "We need your email"),
            ("max_length", "The {{ field }} may have up to {{ max }} characters"),
        ]),
    }
}
```

A message may use the values of the `meta` of its rule, as `{{ max }}`.

## Custom Rules

When a check is not among the available rules, write a rule of your own. Implement
`ValidationRule` for the type of the field, and report the problems on the `Field`:

```rust
# use athenna::prelude::*;
pub struct Slug;

impl ValidationRule<String> for Slug {
    async fn validate(&self, value: &String, field: &mut Field) -> Result<()> {
        if !value.chars().all(|char| char.is_ascii_lowercase() || char == '-') {
            field.report("slug", "The {{ field }} field must be a slug");
        }

        Ok(())
    }
}

#[derive(Debug, Validate)]
pub struct CreatePost {
    #[validate(use(Slug), max_length(80))]
    pub slug: String,
}

# tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
let error = CreatePost::validate(json!({ "slug": "Hello World" })).await.unwrap_err();

assert_eq!(error.details[0]["message"], "The slug field must be a slug");
assert_eq!(error.details[0]["rule"], "slug");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A rule may also have options, as any struct: `use(MaxWords(5))`. The `Field` has the name
of the field, its path, and `get()`, which reads the JSON of another field of the same
object.

### Rules of the Whole Struct

A rule on the struct receives the whole struct, after every field passed. It may report a
problem on one of the fields with `report_on()`:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
#[validate(use(Dates))]
pub struct Trip {
    pub start: u32,
    pub end: u32,
}

pub struct Dates;

impl ValidationRule<Trip> for Dates {
    async fn validate(&self, trip: &Trip, field: &mut Field) -> Result<()> {
        if trip.end < trip.start {
            field.report_on("end", "after_start", "The {{ field }} field must come after the start");
        }

        Ok(())
    }
}
```

### Rules That Cannot Run

A rule that reads the database may find it down. Return the error instead of reporting a
problem: the validation stops, and `validate()` fails with that error, not with a `422`:

```rust
# use athenna::prelude::*;
pub struct Available;

impl ValidationRule<String> for Available {
    async fn validate(&self, _: &String, _: &mut Field) -> Result<()> {
        Err(Exception::new("the database is down"))
    }
}
```

## Creating Errors by Hand

When a check only happens later in your code, create the same error by hand:

```rust
# use athenna::prelude::*;
fn check_phone(phone: &str) -> Result<()> {
    if !phone.chars().all(|char| char.is_ascii_digit()) {
        Err(ValidationError::field("phone", "The phone must have only digits").rule("phone"))?;
    }

    Ok(())
}

let error = check_phone("11 9").unwrap_err();

assert_eq!(error.status, 422);
assert_eq!(error.details[0]["field"], "phone");
```

`and()` adds more problems to the same error.

## Passwords

A `Password` field reads a text, which `Debug` writes as `***` and which never goes to JSON.
Read it with `expose()`, only to hash it:

```rust
# use athenna::prelude::*;
#[derive(Debug, Validate)]
pub struct SignUp {
    #[validate(email)]
    pub email: String,

    #[validate(min_length(12), confirmed)]
    pub password: Password,
}

# tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
let sign_up = SignUp::validate(json!({
    "email": "ana@example.com",
    "password": "correct horse",
    "password_confirmation": "correct horse",
}))
.await?;

let hash = Hash::make(sign_up.password.expose()).await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## JSON Schema

Every struct with `#[derive(Validate)]` also has a JSON Schema, with schemars underneath. The
`///` of the struct and of its fields become descriptions, and the rules become keywords, as
`maxLength` and `format`. `example = ...` gives a field an example:

```rust
# use athenna::prelude::*;
use athenna::validator::schemars::schema_for;

/// A new user.
#[derive(Debug, Validate)]
pub struct CreateUser {
    /// The name shown in the profile.
    #[validate(max_length(60), example = "Ana")]
    pub name: String,
}

let schema = schema_for!(CreateUser);

assert_eq!(schema.get("description"), Some(&json!("A new user.")));
assert_eq!(schema.get("properties").unwrap()["name"]["maxLength"], 60);
```

The schema describes the value after the [transforms](#transforming-values). So a field with
`trim` and `max_length(10)` shows `maxLength: 10`, though it also accepts spaces around the
10 characters.

### Describing Responses

For what your API returns, use `#[derive(Schema)]`. It only describes, and it follows the
attributes of serde, as `rename`, `skip` and `skip_serializing_if`, and
`#[schema(example = ...)]` gives a field an example. A generic struct is named by its types, as
`Single_for_User`:

```rust
# use athenna::prelude::*;
# use athenna::validator::schemars::schema_for;
use serde::Serialize;

/// A user, as the API returns it.
#[derive(Serialize, Schema)]
pub struct User {
    #[schema(example = "Ana")]
    pub name: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub age: Option<u8>,
}

#[derive(Serialize, Schema)]
pub struct Single<T> {
    pub data: T,
}

let schema = schema_for!(Single<User>);

assert_eq!(schema.get("title"), Some(&json!("Single_for_User")));
```
