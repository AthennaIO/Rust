# Strings

> **TL;DR** `Str` changes the case of a text, finds the plural of a word, and creates
> random tokens, UUIDs and ULIDs that nobody can guess.

- [Introduction](#introduction)
- [Available Methods](#available-methods)
    - [Case](#case)
    - [Plurals and Positions](#plurals-and-positions)
    - [Prefixes](#prefixes)
    - [Hiding and Encoding](#hiding-and-encoding)
- [Random Strings and Identifiers](#random-strings-and-identifiers)
    - [Tokens With a Check](#tokens-with-a-check)
    - [UUIDs and ULIDs](#uuids-and-ulids)
    - [One-Time Codes](#one-time-codes)

## Introduction

Athenna includes helpers for texts in `Str`, for common tasks such as writing the name of a
field as a column, finding the plural of a word, and creating tokens. They are functions of
`Str` that take a `&str`, and the prelude imports `Str`, so they are ready to use anywhere:

```rust
use athenna::prelude::*;

let table = Str::pluralize(&Str::to_snake_case("BlogPost"));
let header = Str::to_header_case("content type");

assert_eq!(table, "blog_posts");
assert_eq!(header, "Content-Type");
```

Most of them return a new `String`. `Str::get_prefix()` and `Str::remove_prefix()` return a
part of the text you gave, and `Str::uuid()` and `Str::ulid()` return the types `Uuid` and
`Ulid`.

## Available Methods

The tables below list the functions of `Str`, grouped by what they do.

### Case

These functions write the same words in another case, such as the field of a struct as the
column of a table:

| Method | Result |
| --- | --- |
| `Str::to_camel_case("first_name")` | `firstName` |
| `Str::to_pascal_case("blog post")` | `BlogPost` |
| `Str::to_snake_case("createdAt")` | `created_at` |
| `Str::to_constant_case("maxRetries")` | `MAX_RETRIES` |
| `Str::to_dash_case("My First Post")` | `my-first-post` |
| `Str::to_dot_case("BlogPost")` | `blog.post` |
| `Str::to_header_case("content type")` | `Content-Type` |
| `Str::to_capital_case("emailVerifiedAt")` | `Email Verified At` |
| `Str::to_sentence_case("emailVerifiedAt")` | `Email verified at` |
| `Str::to_no_case("emailVerifiedAt")` | `email verified at` |

Each one returns a new `String`:

```rust
# use athenna::prelude::*;
let column = Str::to_snake_case("createdAt");
let slug = Str::to_dash_case("My First Post");

assert_eq!(column, "created_at");
assert_eq!(slug, "my-first-post");
# assert_eq!(Str::to_camel_case("first_name"), "firstName");
# assert_eq!(Str::to_pascal_case("blog post"), "BlogPost");
# assert_eq!(Str::to_constant_case("maxRetries"), "MAX_RETRIES");
# assert_eq!(Str::to_dot_case("BlogPost"), "blog.post");
# assert_eq!(Str::to_header_case("content type"), "Content-Type");
# assert_eq!(Str::to_capital_case("emailVerifiedAt"), "Email Verified At");
# assert_eq!(Str::to_sentence_case("emailVerifiedAt"), "Email verified at");
# assert_eq!(Str::to_no_case("emailVerifiedAt"), "email verified at");
```

A text is split into words at spaces and symbols, where a lowercase letter meets an
uppercase one, and before the last capital of an acronym. Numbers and accents need a closer
look:

| Method | Result |
| --- | --- |
| `Str::to_snake_case("HTTPServer id")` | `http_server_id` |
| `Str::to_snake_case("user 2 name")` | `user_2_name` |
| `Str::to_camel_case("address_line_1")` | `addressLine_1` |
| `Str::to_snake_case("addressLine_1")` | `address_line_1` |
| `Str::to_pascal_case("item_10_name")` | `Item_10Name` |
| `Str::to_dash_case("Olá Mundo")` | `olá-mundo` |

In `camelCase` and `PascalCase`, a word that starts with a number keeps a `_` before it, so
the text comes back the same in `snake_case`. Letters with accents stay as they are:

```rust
# use athenna::prelude::*;
# assert_eq!(Str::to_snake_case("HTTPServer id"), "http_server_id");
# assert_eq!(Str::to_snake_case("user 2 name"), "user_2_name");
# assert_eq!(Str::to_camel_case("address_line_1"), "addressLine_1");
# assert_eq!(Str::to_snake_case("addressLine_1"), "address_line_1");
# assert_eq!(Str::to_pascal_case("item_10_name"), "Item_10Name");
# assert_eq!(Str::to_dash_case("Olá Mundo"), "olá-mundo");
let field = Str::to_camel_case("address_line_1");

assert_eq!(Str::to_snake_case(&field), "address_line_1");
```

> [!NOTE]
> `Json::to_camel_case()` and `Json::to_snake_case()` rename the keys of an object with other
> rules: a number is a word of its own, so `address2` is `address_2`, and accents are
> removed. See [JSON](json.md).

`Str` keeps a number with the word before it:

```rust
# use athenna::prelude::*;
# assert_eq!(Json::to_snake_case(&json!({ "address2": 1 })), json!({ "address_2": 1 }));
# assert_eq!(Json::to_camel_case(&json!({ "descrição": 1 })), json!({ "descricao": 1 }));
assert_eq!(Str::to_snake_case("address2"), "address2");
```

### Plurals and Positions

| Method | Result |
| --- | --- |
| `Str::pluralize("post")` | `posts` |
| `Str::pluralize("company")` | `companies` |
| `Str::pluralize("person")` | `people` |
| `Str::pluralize("child")` | `children` |
| `Str::pluralize("blog_post")` | `blog_posts` |
| `Str::pluralize("media")` | `media` |
| `Str::singularize("addresses")` | `address` |
| `Str::singularize("people")` | `person` |
| `Str::ordinalize(1)` | `1st` |
| `Str::ordinalize(2)` | `2nd` |
| `Str::ordinalize(3)` | `3rd` |
| `Str::ordinalize(11)` | `11th` |
| `Str::ordinalize(22)` | `22nd` |

You may use them to write a message:

```rust
# use athenna::prelude::*;
# assert_eq!(Str::pluralize("post"), "posts");
# assert_eq!(Str::pluralize("company"), "companies");
# assert_eq!(Str::pluralize("person"), "people");
# assert_eq!(Str::pluralize("child"), "children");
# assert_eq!(Str::pluralize("blog_post"), "blog_posts");
# assert_eq!(Str::pluralize("media"), "media");
# assert_eq!(Str::singularize("addresses"), "address");
# assert_eq!(Str::singularize("people"), "person");
# assert_eq!(Str::ordinalize(1), "1st");
# assert_eq!(Str::ordinalize(2), "2nd");
# assert_eq!(Str::ordinalize(3), "3rd");
# assert_eq!(Str::ordinalize(11), "11th");
# assert_eq!(Str::ordinalize(22), "22nd");
let place = Str::ordinalize(3);

assert_eq!(format!("Ana finished {place}"), "Ana finished 3rd");
assert_eq!(Str::pluralize("Hello world"), "Hello worlds");
assert_eq!(Str::ordinalize(-1), "-1st");
```

`pluralize()` and `singularize()` use the rules of English. In a text with many words, they
change the last one. `ordinalize()` takes an `i64`, so a negative number works too.

### Prefixes

A prefix says what an identifier is, as in `user::10`. It helps when ids of many kinds go
through the same place, such as the keys of a cache. The separator is always `::`:

| Method | Result |
| --- | --- |
| `Str::inject_prefix("user", 10)` | `user::10` |
| `Str::get_prefix("user::10")` | `Some("user")` |
| `Str::get_prefix("10")` | `None` |
| `Str::remove_prefix("user::10")` | `10` |
| `Str::remove_prefix("10")` | `10` |
| `Str::change_prefix("admin", "user::10")` | `admin::10` |
| `Str::change_prefix("admin", "10")` | `admin::10` |

`inject_prefix()` takes anything that can be printed, such as a `Uuid`. A check such as
`Is::uuid()` refuses an id with a prefix, so remove it first:

```rust
# use athenna::prelude::*;
# assert_eq!(Str::inject_prefix("user", 10), "user::10");
# assert_eq!(Str::get_prefix("user::10"), Some("user"));
# assert_eq!(Str::get_prefix("10"), None);
# assert_eq!(Str::remove_prefix("user::10"), "10");
# assert_eq!(Str::remove_prefix("10"), "10");
# assert_eq!(Str::change_prefix("admin", "user::10"), "admin::10");
# assert_eq!(Str::change_prefix("admin", "10"), "admin::10");
let key = Str::inject_prefix("user", Str::uuid());

assert!(!Is::uuid(&key));
assert!(Is::uuid(Str::remove_prefix(&key)));
```

See [Checks](checks.md) for `Is::uuid()` and the other checks.

### Hiding and Encoding

| Method | Result |
| --- | --- |
| `Str::to_redacted_token("1234567890abcdef", 4)` | `1234...+12` |
| `Str::to_redacted_token("1234567890", 10)` | `12345...+5` |
| `Str::normalize_base64("a+b/c==")` | `a-b_c` |

So a token in a log shows only its start:

```rust
# use athenna::prelude::*;
# assert_eq!(Str::to_redacted_token("1234567890abcdef", 4), "1234...+12");
# assert_eq!(Str::to_redacted_token("1234567890", 10), "12345...+5");
# assert_eq!(Str::normalize_base64("a+b/c=="), "a-b_c");
let token = Str::random(40);
let shown = Str::to_redacted_token(&token, 4);

assert_eq!(shown, format!("{}...+36", &token[..4]));
```

`to_redacted_token()` shows the first characters of a token, so you may tell which one it
is in a log or on a screen without revealing it. The number at the end is how many
characters are hidden, and it never shows more than half of them.

`normalize_base64()` changes a base64 text so a URL may carry it: `+` becomes `-`, `/`
becomes `_`, and the `=` are removed.

## Random Strings and Identifiers

When you create a token, an invitation link or the id of a row, use these functions.
Everything they create comes from the random generator of the operating system, so nobody
can guess the next one:

```rust
# use athenna::prelude::*;
let token: String = Str::random(40);               // 40 letters and digits
let checked: String = Str::random_with_crc(40);    // 40 characters, the last 7 check the others
let id: Uuid = Str::uuid();                        // a UUID of version 4
let ordered: Ulid = Str::ulid();                   // a ULID, such as 01ARZ3NDEKTSV4RRFFQ69G5FAV
let code: String = Str::otp();                     // 6 digits and capitals, such as 7KQ2ZD
let color: String = Str::generate_random_color();  // a color, such as #1a2b3c
# assert_eq!(token.len(), 40);
# assert!(token.chars().all(|character| character.is_ascii_alphanumeric()));
# assert_eq!(checked.len(), 40);
# assert!(Str::has_valid_crc(&checked));
# assert_eq!(id.get_version_num(), 4);
# assert!(Is::ulid(&ordered.to_string()));
# assert!(Is::ulid("01ARZ3NDEKTSV4RRFFQ69G5FAV"));
# assert_eq!(code.len(), 6);
# assert!(code.chars().all(|character| character.is_ascii_digit() || character.is_ascii_uppercase()));
# assert_eq!(color.len(), 7);
# assert!(color.starts_with('#'));
# assert!(color[1..].chars().all(|character| character.is_ascii_hexdigit()));
```

For a token that nobody may guess, use at least 22 characters in `Str::random()`.

### Tokens With a Check

`Str::random_with_crc()` creates a token whose last 7 characters are calculated from the
others. When a token arrives, `Str::has_valid_crc()` refuses what is not one, such as a
token that was cut in half, before you ask the database:

```rust
# use athenna::prelude::*;
let token = Str::random_with_crc(40);

assert!(Str::has_valid_crc(&token));
assert!(!Str::has_valid_crc(&token[1..]));
assert!(!Str::has_valid_crc("not a token"));
```

A size of 7 or less has no room for the check, so the token is only random.

> [!WARNING]
> The check only finds mistakes. It is not a signature: anyone may create a token that
> passes it, so always look for the token in the database after it.

### UUIDs and ULIDs

`Str::uuid()` returns a `Uuid`, and `Str::ulid()` returns a `Ulid`. They use less memory
than a text, and `to_string()` writes them when you need one:

```rust
# use athenna::prelude::*;
let id = Str::uuid();
let text = id.to_string();

assert_eq!(text.len(), 36);
assert!(Is::uuid(&text));
```

A ULID starts with the time it was created, so one created in a later millisecond comes
after the older ones when they are sorted. That makes it a good key for a table that grows.
Two created in the same millisecond may come in any order, and who sees a ULID may read
when it was created:

```rust
# use athenna::prelude::*;
let first = Str::ulid();

std::thread::sleep(2.milliseconds());

let second = Str::ulid();

assert!(first < second);
assert!(first.to_string() < second.to_string());
assert!(first.timestamp_ms() > 0);
```

To read one from a text, such as a param of a route, use `Uuid::parse_str()` and
`Ulid::from_string()`. Both return an error when the text is not one:

```rust
# use athenna::prelude::*;
let id = Uuid::parse_str("50bc9524-c4b3-11ec-9d64-0242ac120002");
let ordered = Ulid::from_string("01ARZ3NDEKTSV4RRFFQ69G5FAV");

assert!(id.is_ok());
assert!(ordered.is_ok());
assert!(Uuid::parse_str("50bc9524").is_err());
```

`Uuid` and `Ulid` come from the crates `uuid` and `ulid`, so their other methods are in the
docs of those crates.

### One-Time Codes

`Str::otp()` creates a code of 6 characters, with digits and capitals, for a person to
type, such as the code of an email that confirms a login:

```rust
# use athenna::prelude::*;
let code = Str::otp();

assert_eq!(code.len(), 6);
assert!(code.chars().all(|character| character.is_ascii_digit() || character.is_ascii_uppercase()));
```

> [!WARNING]
> A code this short can be found by trying. Make it expire after a few minutes, and limit
> how many times a person may try.
