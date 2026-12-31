# Checks

> **TL;DR** `Is` answers yes or no about a value: whether a text is a UUID or an IP,
> whether a list is empty, or which type a JSON value has.

- [Introduction](#introduction)
- [Formats of a Text](#formats-of-a-text)
    - [Brazilian Documents](#brazilian-documents)
- [Presence of a Value](#presence-of-a-value)
    - [Empty Values of Your Own Types](#empty-values-of-your-own-types)
- [Types of a JSON Value](#types-of-a-json-value)
- [The Operating System](#the-operating-system)

## Introduction

`Is` checks what a value is: whether a text is a UUID, whether a list is empty, or which
type a JSON value has. Each check is a function that returns a `bool`:

```rust
use athenna::prelude::*;

let body = json!({ "id": "50bc9524-c4b3-11ec-9d64-0242ac120002", "tags": [] });

assert!(Is::uuid(body["id"].as_str().unwrap_or_default()));
assert!(Is::empty(&body["tags"]));
assert!(!Is::defined(&body["name"]));
```

## Formats of a Text

These checks tell if a text has a format:

```rust
# use athenna::prelude::*;
assert!(Is::uuid("50bc9524-c4b3-11ec-9d64-0242ac120002"));
assert!(Is::ulid("01ARZ3NDEKTSV4RRFFQ69G5FAV"));
assert!(Is::json(r#"{ "name": "Ana" }"#));
assert!(Is::ip("https://127.0.0.1:3000/users"));
assert!(Is::css_path("resources/css/app.scss"));
```

| Method | What it checks |
| --- | --- |
| `Is::uuid(text)` | A UUID of any version, with its hyphens. A prefix, such as `user::`, makes it fail |
| `Is::ulid(text)` | A ULID, in uppercase and without a prefix |
| `Is::json(text)` | A valid JSON text, such as `{}`, `[]` or `1` |
| `Is::ip(text)` | An IP of version 4 or 6. It may have `http://`, a port and a path |
| `Is::css_path(path)` | A stylesheet: `.css`, `.scss`, `.sass`, `.less`, `.styl`, `.stylus`, `.pcss` or `.postcss`. A query, as in `app.css?v=2`, is ignored |

A host name is not an IP, so `Is::ip("http://localhost:3000")` is `false`.

### Brazilian Documents

`Is` also checks the CEP, the CPF and the CNPJ. Their dots, slashes and hyphens are
optional. The CPF and the CNPJ check their last two digits, so most typing mistakes fail:

```rust
# use athenna::prelude::*;
assert!(Is::cep("01001-000"));
assert!(Is::cpf("111.444.777-35"));
assert!(Is::cpf("11144477735"));
assert!(!Is::cpf("111.444.777-36"));
assert!(Is::cnpj("11.222.333/0001-81"));
assert!(Is::cnpj("12.ABC.345/01DE-35"));
```

| Method | What it checks |
| --- | --- |
| `Is::cep(text)` | The format of a CEP, the postal code. It does not tell if the address exists |
| `Is::cpf(text)` | A CPF, the document of a person. A CPF with every digit the same, such as `111.111.111-11`, fails |
| `Is::cnpj(text)` | A CNPJ, the document of a company, including the CNPJ with letters of July 2026 |

## Presence of a Value

These checks tell if there is a value. They accept an `Option` or a JSON value, where
`null` and a missing key count as no value:

```rust
# use athenna::prelude::*;
let name: Option<String> = None;
let body = json!({ "name": "Ana" });

assert!(Is::null(&name));
assert!(Is::defined(&body["name"]));
assert!(Is::undefined(&body["age"]));
```

| Method | Result |
| --- | --- |
| `Is::defined(value)` | `true` when there is a value |
| `Is::null(value)` | `true` for `None`, and for `null` in a JSON |
| `Is::undefined(value)` | The same as `Is::null()`, because Rust has no `undefined` |

To use the value right after the check, `if let Some(name) = name` does both at once.

`Is::empty()` tells if a value has nothing inside. It accepts a text, a list, a map, a set,
an `Option` and a JSON value. A text with only spaces is empty, and so is `None`:

```rust
# use athenna::prelude::*;
assert!(Is::empty("  "));
assert!(Is::empty(&Vec::<u8>::new()));
assert!(Is::empty(&None::<String>));
assert!(!Is::empty(&Some("Ana")));
```

In a JSON value, `null`, `""`, `[]` and `{}` are empty, and so are `0` and `false`:

```rust
# use athenna::prelude::*;
assert!(Is::empty(&json!(0)));
assert!(Is::empty(&json!(false)));
assert!(Is::empty(&json!({})));
assert!(!Is::empty(&json!("Ana")));
```

### Empty Values of Your Own Types

`Is::empty()` accepts any type with the trait `MaybeEmpty`. You may implement it for a
type of your application, with the method `has_nothing()`:

```rust
# use athenna::prelude::*;
use athenna::common::MaybeEmpty;

struct Cart {
    products: Vec<String>,
}

impl MaybeEmpty for Cart {
    fn has_nothing(&self) -> bool {
        self.products.is_empty()
    }
}

assert!(Is::empty(&Cart { products: vec![] }));
```

In the same way, `Is::defined()`, `Is::null()` and `Is::undefined()` accept any type with
the trait `MaybeNull`, whose method is `is_null()`.

## Types of a JSON Value

These checks tell the type of a JSON value, such as a field of a request. They only accept
a `Value`, because the compiler already knows the type of everything else:

```rust
# use athenna::prelude::*;
let body = json!({ "name": "Ana", "age": 30, "tags": ["admin"] });

assert!(Is::string(&body["name"]));
assert!(Is::integer(&body["age"]));
assert!(Is::array(&body["tags"]));
assert_eq!(Is::kind_of(&body), "object");
```

| Method | Result |
| --- | --- |
| `Is::kind_of(value)` | The name of the type: `null`, `boolean`, `number`, `string`, `array` or `object` |
| `Is::string(value)` | `true` for a text |
| `Is::number(value)` | `true` for a number, with or without decimals |
| `Is::integer(value)` | `true` for a number without decimals. `10.0` is one |
| `Is::float(value)` | `true` for a number with decimals, such as `10.5` |
| `Is::boolean(value)` | `true` for `true` and `false` |
| `Is::object(value)` | `true` for an object, such as `{ "name": "Ana" }` |
| `Is::array(value)` | `true` for a list |
| `Is::array_of_objects(value)` | `true` for a list with at least one item, and only objects |

## The Operating System

These checks tell for which system your application was compiled:

```rust
# use athenna::prelude::*;
assert_eq!(Is::linux(), std::env::consts::OS == "linux");
assert_eq!(Is::mac(), std::env::consts::OS == "macos");
assert_eq!(Is::windows(), std::env::consts::OS == "windows");
```

`Is::linux()`, `Is::mac()` and `Is::windows()` are decided when the application is
compiled, so they cost nothing at run time.
