# JSON

> **TL;DR** Use `Json` to read and change JSON with paths such as `users[0].name`,
> `ObjectBuilder` to build an object, `Clean` to take out empty values and `Parser` to
> convert to and from other formats.

- [Introduction](#introduction)
- [Creating JSON Values](#creating-json-values)
- [Paths](#paths)
- [Reading and Changing Values](#reading-and-changing-values)
    - [Picking and Omitting Keys](#picking-and-omitting-keys)
    - [Accepting Only Some Fields](#accepting-only-some-fields)
    - [Comparing Values](#comparing-values)
    - [Other Json Methods](#other-json-methods)
- [Building Objects](#building-objects)
    - [Null Values](#null-values)
    - [Reading a Builder](#reading-a-builder)
    - [Checking Keys](#checking-keys)
- [Cleaning Values](#cleaning-values)
- [Converting JSON](#converting-json)
    - [Base64](#base64)
    - [Forms and Query Strings](#forms-and-query-strings)
    - [YAML](#yaml)
    - [CSV](#csv)
- [Parsing Other Formats](#parsing-other-formats)
    - [Time](#time)
    - [Sizes](#sizes)
    - [Texts and Lists](#texts-and-lists)
    - [HTTP Statuses and MIME Types](#http-statuses-and-mime-types)
    - [Database URLs](#database-urls)
    - [HTML](#html)

## Introduction

APIs speak JSON. Athenna uses the JSON of Rust, the `Value` of serde_json, and adds
helpers to work with it:

- `Json` reads and changes values with paths, such as `users[0].name`.
- `ObjectBuilder` builds an object key by key.
- `Clean` removes `null` and empty values.
- `Parser` converts JSON to other formats, such as base64, YAML and CSV, and reads many
  other formats, such as times, sizes and database URLs.

All of them work with the same `Value`:

```rust
use athenna::prelude::*;

let user = json!({ "name": "Ana", "address": { "city": "Lima" }, "password": "secret" });

assert_eq!(Json::get(&user, "address.city"), Some(&json!("Lima")));
assert_eq!(Json::omit(&user, &["password", "address"]), json!({ "name": "Ana" }));
```

## Creating JSON Values

The prelude brings the `json!` macro and the `Value` type of serde_json. `json!` writes
any value as you would write it in JSON, and it may use your variables. Reading a key that
does not exist with `[]` gives `Value::Null`:

```rust
# use athenna::prelude::*;
let name = "Ana";
let user = json!({ "name": name, "tags": ["admin"], "deleted_at": null });

assert_eq!(user["name"], "Ana");
assert_eq!(user["tags"][0], "admin");
assert!(user["deleted_at"].is_null());
assert_eq!(user["email"], Value::Null);
```

`Json::parse()` reads a JSON text. It returns `None` when the text is not valid. It reads
into a `Value`, or into any type that implements `Deserialize`:

```rust
# use athenna::prelude::*;
let user: Option<Value> = Json::parse(r#"{ "name": "Ana" }"#);

assert_eq!(user, Some(json!({ "name": "Ana" })));
assert_eq!(Json::parse::<Value>("not JSON"), None);
```

## Paths

The methods of `Json` and `ObjectBuilder` that receive a key also accept a path. The only
one that does not is `Json::fillable()`. A dot goes inside an object, and a number goes
inside a list. `users[0].name` and `users.0.name` are the same path.

`Json::get()` finds a value, and `Json::set()` writes one, creating the objects and the
lists in the way:

```rust
# use athenna::prelude::*;
let mut user = json!({ "addresses": [{ "city": "Lima" }] });

assert_eq!(Json::get(&user, "addresses[0].city"), Some(&json!("Lima")));
assert_eq!(Json::get(&user, "addresses.0.city"), Some(&json!("Lima")));
assert_eq!(Json::get(&user, "addresses[1].city"), None);
assert_eq!(Json::get(&user, ""), Some(&user));

Json::set(&mut user, "addresses[1].city", "Cusco");
Json::set(&mut user, "contact.email", "ana@example.com");

assert_eq!(user, json!({
    "addresses": [{ "city": "Lima" }, { "city": "Cusco" }],
    "contact": { "email": "ana@example.com" }
}));
```

An empty path in `Json::get()` is the value itself. A `null` that exists is
`Some(&Value::Null)`, and a key that does not exist is `None`. For a default, you may write
`Json::get(&user, "path").unwrap_or(&default)`.

A key that has a dot in its name wins over the path. In `{ "user.name": "Ana" }`, the path
`user.name` is that key:

```rust
# use athenna::prelude::*;
let flat = json!({ "user.name": "Ana" });

assert_eq!(Json::get(&flat, "user.name"), Some(&json!("Ana")));
```

> [!NOTE]
> `Json::set()` ignores a number more than 1,000 positions after the end of a list. A path
> that came from a request, such as `items.999999999`, could use all the memory.

## Reading and Changing Values

### Picking and Omitting Keys

`Json::pick()` returns a copy with only some keys, in the same places. `Json::omit()`
returns a copy without them. The keys may be paths:

```rust
# use athenna::prelude::*;
let response = json!({ "users": [{ "name": "Ana", "password": "secret" }], "total": 1 });

assert_eq!(Json::pick(&response, &["users[0].name"]), json!({ "users": [{ "name": "Ana" }] }));
assert_eq!(
    Json::omit(&response, &["users[0].password", "total"]),
    json!({ "users": [{ "name": "Ana" }] })
);
```

### Accepting Only Some Fields

When a request sends a body, accept only the fields you expect. `Json::fillable()` keeps
the keys of the list that are not `null`, so a user cannot send `is_admin` on their own.
`0`, `false` and `""` are kept. It reads only the first
level of the object:

```rust
# use athenna::prelude::*;
let body = json!({ "name": "Ana", "active": false, "nickname": null, "is_admin": true });

assert_eq!(
    Json::fillable(&body, &["name", "active", "nickname", "email"]),
    json!({ "name": "Ana", "active": false })
);
```

### Comparing Values

The `==` of `Value` says that `20` and `20.0` are different. `Json::is_equal()` compares
numbers by their value, and the order of the keys does not matter. The order of a list
still matters:

```rust
# use athenna::prelude::*;
assert_ne!(json!(20), json!(20.0));
assert!(Json::is_equal(&json!({ "age": 20, "name": "Ana" }), &json!({ "name": "Ana", "age": 20.0 })));
assert!(!Json::is_equal(&json!([1, 2]), &json!([2, 1])));
```

`Json::diff()` returns what changed from one value to another. Objects are compared key by
key, inside each other too. A key that was removed is `null`. Other values, lists
included, are returned whole when they changed:

```rust
# use athenna::prelude::*;
let before = json!({ "name": "Ana", "address": { "city": "Lima", "zip": "15001" }, "phone": "555" });
let after = json!({ "name": "Ana", "address": { "city": "Cusco", "zip": "15001" } });

assert_eq!(
    Json::diff(&before, &after),
    json!({ "address": { "city": "Cusco" }, "phone": null })
);
```

### Other Json Methods

| Method | Result |
| --- | --- |
| `Json::builder()` | A new [`ObjectBuilder`](#building-objects) |
| `Json::to_camel_case(value)` | A copy with every key in `camelCase`, inside objects and lists too |
| `Json::to_snake_case(value)` | A copy with every key in `snake_case`, inside objects and lists too |
| `Json::sort(value)` | A copy with the keys of every object in alphabetical order |
| `Json::get_json(text)` | Every valid JSON object written inside a text, such as the answer of an AI |

The keys change inside lists too, and `Json::get_json()` finds the objects in any text:

```rust
# use athenna::prelude::*;
let user = json!({ "first_name": "Ana", "addresses": [{ "zip_code": "15001" }] });

assert_eq!(
    Json::to_camel_case(&user),
    json!({ "firstName": "Ana", "addresses": [{ "zipCode": "15001" }] })
);
assert_eq!(Json::to_snake_case(&json!({ "firstName": "Ana" })), json!({ "first_name": "Ana" }));
assert_eq!(Json::to_snake_case(&json!({ "address2": "Lima" })), json!({ "address_2": "Lima" }));
assert_eq!(Json::sort(&json!({ "name": "Ana", "city": "Lima" })).to_string(), r#"{"city":"Lima","name":"Ana"}"#);

let answer = r#"The user is {"name":"Ana"} and lives in {"city":"Lima"}."#;

assert_eq!(Json::get_json(answer), [r#"{"name":"Ana"}"#, r#"{"city":"Lima"}"#]);
```

When two keys become the same in `to_camel_case()` or `to_snake_case()`, the last one wins.
In the keys, a number is a word of its own, unlike in `Str::to_snake_case()`: `address2` is
`address_2` in `snake_case`.

## Building Objects

`ObjectBuilder` builds an object key by key, with paths. You may start one with
`Json::builder()` or `ObjectBuilder::new()`. Each method returns the builder, so the calls
may be chained:

```rust
# use athenna::prelude::*;
let mut user = Json::builder();

user.set("name", "Ana")
    .set("address.city", "Lima")
    .set("tags[0]", "admin")
    .set("deleted_at", None::<String>);

assert_eq!(
    user.object(),
    &json!({ "name": "Ana", "address": { "city": "Lima" }, "tags": ["admin"], "deleted_at": null })
);
```

A `None` becomes `null`. You may also start from a value you already have:

| Method | What it does |
| --- | --- |
| `ObjectBuilder::from(value)` | Puts a value inside a builder |
| `Parser::object_to_builder(value)` | The same as `ObjectBuilder::from(value)` |
| `Parser::array_object_to_array_builder(values)` | Puts each value of a `Vec<Value>` inside a builder |
| `set_object(value)` | Changes the whole object of a builder |

### Null Values

By default, a `null` is written as `null`. `ignore_null()` skips it, `default_value()`
writes another value in its place, and `set_or()` gives a default to one key:

```rust
# use athenna::prelude::*;
let nickname: Option<String> = None;

let mut user = Json::builder();
user.ignore_null().set("name", "Ana").set("nickname", nickname.clone());
assert_eq!(user.object(), &json!({ "name": "Ana" }));

let mut user = Json::builder();
user.default_value("unknown").set("nickname", nickname.clone());
assert_eq!(user.object(), &json!({ "nickname": "unknown" }));

let mut user = Json::builder();
user.set_or("nickname", nickname, "Ana");
assert_eq!(user.object(), &json!({ "nickname": "Ana" }));
```

### Reading a Builder

| Method | Result |
| --- | --- |
| `get(key)` | The value of a key, or `None`. A `null` that was written is `Some(&Value::Null)` |
| `object()` | The whole object, as `&Value` |
| `into_value()` | The object, taken out of the builder |
| `keys()`, `values()`, `entries()` | The keys, the values, or both, of the first level, in order |
| `omit(keys)`, `pick(keys)` | A copy without or with only some keys, as [`Json::pick()`](#picking-and-omitting-keys) |
| `delete(key)` | Removes a key. The others keep their order |

The keys may be paths here too:

```rust
# use athenna::prelude::*;
let mut user = ObjectBuilder::from(json!({
    "name": "Ana",
    "age": 22,
    "address": { "city": "Lima", "zip": "15001" }
}));

user.delete("address.zip");

assert_eq!(user.get("address.city"), Some(&json!("Lima")));
assert_eq!(user.keys().collect::<Vec<_>>(), ["name", "age", "address"]);
assert_eq!(user.pick(&["name"]), json!({ "name": "Ana" }));

let value: Value = user.into_value();

assert_eq!(value["address"], json!({ "city": "Lima" }));
```

### Checking Keys

| Method | Result |
| --- | --- |
| `is(key, values)` | Whether the key has one of the values. Numbers are compared by their value |
| `is_not(key, values)` | Whether the key has none of the values |
| `exists(key)` | Whether the key exists and is not `null` |
| `not_exists(key)` | Whether the key does not exist, or is `null` |
| `exists_all(keys)` | Whether all the keys exist |
| `not_exists_all(keys)` | Whether at least one of the keys does not exist |

`0`, `false` and `""` exist:

```rust
# use athenna::prelude::*;
let user = ObjectBuilder::from(json!({ "role": "admin", "age": 0, "deleted_at": null }));

assert!(user.is("role", ["admin", "owner"]));
assert!(user.is_not("role", ["guest"]));
assert!(user.exists("age"));
assert!(user.not_exists("deleted_at"));
assert!(user.exists_all(&["role", "age"]));
assert!(user.not_exists_all(&["role", "email"]));
```

## Cleaning Values

`Clean` removes what has no value from lists and objects.
`0` and `false` are values, so they stay:

| Method | What it removes |
| --- | --- |
| `Clean::clean_array(values)` | `null` and `""` from a list |
| `Clean::clean_object(value)` | The keys that are `null` or `""` |
| `Clean::deep_clean_array(values)` | `null`, texts with only spaces, and empty lists and objects, also inside each other |
| `Clean::deep_clean_object(value)` | The keys that are `null`, texts with only spaces, or empty lists and objects, also inside each other |

The methods without `deep` leave what is inside other lists and objects as it is:

```rust
# use athenna::prelude::*;
let user = json!({
    "name": "Ana",
    "email": null,
    "nickname": "",
    "age": 0,
    "tags": [],
    "address": { "city": " " }
});

assert_eq!(
    Clean::clean_object(&user),
    json!({ "name": "Ana", "age": 0, "tags": [], "address": { "city": " " } })
);
assert_eq!(Clean::deep_clean_object(&user), json!({ "name": "Ana", "age": 0 }));

let values = [json!("Ana"), json!(null), json!(""), json!(false), json!([null])];

assert_eq!(Clean::clean_array(&values), [json!("Ana"), json!(false), json!([null])]);
assert_eq!(Clean::deep_clean_array(&values), [json!("Ana"), json!(false)]);
```

## Converting JSON

`Parser` converts a value from one format to another. The methods that receive a value,
except `json_to_form_data()`, take anything that implements `Serialize`, such as a `Value`
or your own struct.

### Base64

| Method | Result |
| --- | --- |
| `Parser::object_to_base64(value)` | The value as JSON in base64 |
| `Parser::object_to_base64_or_none(value)` | The same, after [`Clean::deep_clean_object()`](#cleaning-values). It is `None` when nothing is left |
| `Parser::base64_to_object::<T>(text)` | The value read back |
| `Parser::object_to_base64_url(value)` | The value as JSON in base64 that is safe in an address, without `=` |
| `Parser::object_to_base64_url_or_none(value)` | The same, after `Clean::deep_clean_object()`. It is `None` when nothing is left |
| `Parser::base64_url_to_object::<T>(text)` | The value read back. It accepts the text with or without `=` |

The base64 for an address is useful for a cursor in a query string:

```rust
# use athenna::prelude::*;
let cursor = Parser::object_to_base64_url(&json!({ "page": 2 }))?;
let page: Value = Parser::base64_url_to_object(&cursor)?;

assert_eq!(cursor, "eyJwYWdlIjoyfQ");
assert_eq!(page, json!({ "page": 2 }));
assert_eq!(Parser::object_to_base64(&json!({ "hello": "world" }))?, "eyJoZWxsbyI6IndvcmxkIn0=");
assert_eq!(Parser::object_to_base64_url_or_none(&json!({ "search": "" }))?, None);
# Ok::<(), Exception>(())
```

A base64 text that came from a request is data from outside. Check what is inside it, as
you check any other data a user sends.

### Forms and Query Strings

`Parser::json_to_form_data()` writes the first level of a `Value` object as a form, and
encodes the values as `encodeURIComponent` of JavaScript does. `null` is empty, and lists
and objects are written as JSON. `Parser::form_data_to_json()` reads a form, or the query of an
address, as an object of texts. A `?` at the start is ignored, and `+` is a space:

```rust
# use athenna::prelude::*;
let form = Parser::json_to_form_data(&json!({ "name": "Ana Lima", "email": "ana@example.com" }));

assert_eq!(form, "name=Ana%20Lima&email=ana%40example.com");
assert_eq!(
    Parser::form_data_to_json("?name=Ana+Lima&age=22"),
    json!({ "name": "Ana Lima", "age": "22" })
);
```

### YAML

YAML needs the `yaml` feature of `athenna`. `Parser::object_to_yaml_string()` writes a
value as YAML, and `Parser::yaml_string_to_object()` reads it into any type. A text that
would use too much memory, such as aliases inside aliases, is refused:

```rust
# use athenna::prelude::*;
let yaml = Parser::object_to_yaml_string(&json!({ "name": "Ana" }))?;
let user: Value = Parser::yaml_string_to_object("name: Ana\nage: 22")?;

assert_eq!(yaml, "name: Ana\n");
assert_eq!(user, json!({ "name": "Ana", "age": 22 }));
# Ok::<(), Exception>(())
```

### CSV

CSV needs the `csv` feature of `athenna`. `Parser::array_to_csv()` writes a list of objects
as CSV, with the keys in the first line. The columns are every key, in the order they
first appear. Objects inside are written as `parent.child` columns, and lists as JSON. A
key that an item does not have is empty:

```rust
# use athenna::prelude::*;
let users = json!([
    { "id": 1, "name": "Ana", "address": { "city": "Lima" }, "tags": ["admin"] },
    { "id": 2, "name": "Lima, Ana" }
]);

assert_eq!(
    Parser::array_to_csv(&users)?,
    "id,name,address.city,tags\n1,Ana,Lima,\"[\"\"admin\"\"]\"\n2,\"Lima, Ana\",,"
);
# Ok::<(), Exception>(())
```

`Parser::csv_to_array()` reads a CSV as a list of objects. Each value that is valid JSON is
read as JSON, so `1` is a number and `true` is a boolean. The others are texts:

```rust
# use athenna::prelude::*;
let users = Parser::csv_to_array("id,name,active\n1,Ana,true")?;

assert_eq!(users, [json!({ "id": 1, "name": "Ana", "active": true })]);
# Ok::<(), Exception>(())
```

For a big file, `Parser::csv_stream()` reads one line at a time, from anything that
implements `std::io::Read`, such as `std::fs::File::open(Path::storage("users.csv"))?`.
A big file uses little memory. Each item is a `Result`, because each line may be
invalid:

```rust
# use athenna::prelude::*;
let csv = "name,city\nAna,Lima\nBia,Cusco";
let mut cities = Vec::new();

for user in Parser::csv_stream(csv.as_bytes()) {
    cities.push(user?["city"].clone());
}

assert_eq!(cities, [json!("Lima"), json!("Cusco")]);
# Ok::<(), Exception>(())
```

`Parser::csv_stream()` blocks the thread while it reads. In async code, read it inside
`tokio::task::spawn_blocking`.

## Parsing Other Formats

`Parser` also reads and writes formats that are not JSON.

### Time

`Parser` also reads a time that a person writes, such as `15m` or `2 days`, and writes one
back. See [Reading a Time From Text](dates.md#reading-a-time-from-text).

### Sizes

A kilobyte has 1024 bytes:

| Method | Result |
| --- | --- |
| `Parser::size_to_byte(bytes)` | The bytes of a `u64` as a size, such as `1.5MB` |
| `Parser::byte_to_size(text)` | A size, such as `1.5MB` or `512 kb`, as bytes. A number alone is in bytes |

The units are `B`, `KB`, `MB`, `GB`, `TB` and `PB`, in any case:

```rust
# use athenna::prelude::*;
assert_eq!(Parser::size_to_byte(512), "512B");
assert_eq!(Parser::size_to_byte(1_572_864), "1.5MB");
assert_eq!(Parser::byte_to_size("1KB")?, 1024);
assert_eq!(Parser::byte_to_size("1.5 mb")?, 1_572_864);
assert!(Parser::byte_to_size("1KiB").is_err());
# Ok::<(), Exception>(())
```

### Texts and Lists

| Method | Result |
| --- | --- |
| `Parser::string_to_array(text, separator)` | The parts of a text, without the spaces around each one |
| `Parser::array_to_string(values)` | The texts joined as a person writes a list: `1, 2 and 3` |
| `Parser::array_to_string_with(values, separator, last)` | The texts joined with a separator, and another one before the last |
| `Parser::string_to_number(text)` | The digits of a text read as one `u64`. It fails when there are none, or too many for a `u64` |

For example:

```rust
# use athenna::prelude::*;
assert_eq!(Parser::string_to_array("Ana, Bia ,Lima", ","), ["Ana", "Bia", "Lima"]);
assert_eq!(Parser::array_to_string(&["Ana", "Bia", "Lima"]), "Ana, Bia and Lima");
assert_eq!(Parser::array_to_string_with(&["Ana", "Bia", "Lima"], ", ", " or "), "Ana, Bia or Lima");
assert_eq!(Parser::string_to_number("Order #1,500")?, 1500);
assert!(Parser::string_to_number("none").is_err());
# Ok::<(), Exception>(())
```

`Parser::string_to_number()` ignores everything but the digits, so `100.000,00` is
`10000000`. To read separate numbers, see [Numbers](numbers.md).

### HTTP Statuses and MIME Types

| Method | Result |
| --- | --- |
| `Parser::status_code_to_reason(status)` | The name of an HTTP status in `CONSTANT_CASE`, or `None` |
| `Parser::reason_to_status_code(reason)` | The status of a name, written in any case, or `None`. Older names also work, such as `REQUEST_ENTITY_TOO_LARGE` for 413 |
| `Parser::path_to_mime(path)` | The MIME type of a file by its extension, or `None` |

For example:

```rust
# use athenna::prelude::*;
assert_eq!(Parser::status_code_to_reason(404).as_deref(), Some("NOT_FOUND"));
assert_eq!(Parser::reason_to_status_code("Not Found"), Some(404));
assert_eq!(Parser::reason_to_status_code("REQUEST_ENTITY_TOO_LARGE"), Some(413));
assert_eq!(Parser::path_to_mime("avatars/ana.png"), Some("image/png"));
assert_eq!(Parser::path_to_mime("README"), None);
```

### Database URLs

`Parser::db_url_to_connection_obj()` reads a database URL as a `ConnectionObject`. The user
and the password are decoded, so `p%40ss` is `p@ss`. `Parser::connection_obj_to_db_url()`
writes it back, and encodes them again:

```rust
# use athenna::prelude::*;
let url = "postgresql://ana:p%40ss@localhost:5432/app?ssl=true";
let connection = Parser::db_url_to_connection_obj(url)?;

assert_eq!(connection.protocol, "postgresql");
assert_eq!(connection.user.as_deref(), Some("ana"));
assert_eq!(connection.password.as_ref().map(|password| password.expose().as_str()), Some("p@ss"));
assert_eq!(connection.hosts, ["localhost"]);
assert_eq!(connection.port, Some(5432));
assert_eq!(connection.database, "app");
assert_eq!(connection.options["ssl"], "true");
assert_eq!(Parser::connection_obj_to_db_url(&connection), url);
# Ok::<(), Exception>(())
```

A `ConnectionObject` has these fields:

| Field | What it has |
| --- | --- |
| `protocol` | Such as `postgresql` or `mysql` |
| `user` | The user, as `Option<String>` |
| `password` | The password, as `Option<Secret<String>>` |
| `hosts` | The hosts. A cluster, such as `a:5432,b:5432`, has more than one, each with its own port |
| `port` | The port of a single host |
| `database` | The name of the database. It may be empty, as in `redis://localhost:6379` |
| `options` | The options after the `?`, as texts |

The password is a [`Secret`](secrets.md), so a log of the `ConnectionObject` shows `***`.
The URL of `connection_obj_to_db_url()` has the real password. The error of an invalid URL
does not have the URL either, because it may have a password:

```rust
# use athenna::prelude::*;
let connection = Parser::db_url_to_connection_obj("redis://:p%40ss@localhost:6379")?;

assert!(!format!("{connection:?}").contains("p@ss"));
assert!(Parser::db_url_to_connection_obj("localhost:6379").is_err());
# Ok::<(), Exception>(())
```

### HTML

`Parser::json_to_html()` writes an `HtmlElement` as HTML. You may build the element with
`HtmlElement::new(tag)`, `attribute(name, value)` and `child(html)`. An attribute with
`true` writes only its name, and one with `false` or `null` is left out. An element without
an end tag, such as `link`, ends with `/>`:

```rust
# use athenna::prelude::*;
let script = HtmlElement::new("script")
    .attribute("type", "module")
    .attribute("src", "/app.js")
    .attribute("defer", true)
    .attribute("async", false);
let style = HtmlElement::new("link").attribute("rel", "stylesheet").attribute("href", "/app.css");
let card = HtmlElement::new("div").child("<p>Ana</p>");

assert_eq!(Parser::json_to_html(&script), r#"<script type="module" src="/app.js" defer></script>"#);
assert_eq!(Parser::json_to_html(&style), r#"<link rel="stylesheet" href="/app.css" />"#);
assert_eq!(Parser::json_to_html(&card), "<div><p>Ana</p></div>");
```

The fields of an `HtmlElement` are public too: `tag`, `attributes`, as a list of names and
values, and `children`, one HTML per line.

> [!WARNING]
> The values of the attributes are escaped, so a value from a user cannot add a tag. A link
> from a user may still be `javascript:`, so check it first. The children are written as
> they are, so put only HTML that you trust in them.

`Parser::link_to_href()` escapes a text for HTML, and turns each `http` and `https` address
into a link:

```rust
# use athenna::prelude::*;
assert_eq!(
    Parser::link_to_href("See https://example.com <b>now</b>"),
    r#"See <a href="https://example.com">https://example.com</a> &lt;b&gt;now&lt;/b&gt;"#
);
```
