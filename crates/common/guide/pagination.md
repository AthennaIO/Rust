# Pagination

> **TL;DR** `PaginatedResponse` answers one page of a list, with its numbers and links, and
> `CursorPaginatedResponse` one page that starts after a cursor. `FilterOptions` reads what the
> client asked for: the page, a search, the fields and the conditions.

- [Introduction](#introduction)
- [Paginating a List](#paginating-a-list)
    - [Pagination Options](#pagination-options)
    - [The Numbers of a Page](#the-numbers-of-a-page)
    - [The Links of a Page](#the-links-of-a-page)
    - [Lists Without a Total](#lists-without-a-total)
    - [Changing the Items](#changing-the-items)
- [Paginating With a Cursor](#paginating-with-a-cursor)
- [Filters](#filters)
    - [Filter Options](#filter-options)
    - [Conditions](#conditions)
    - [Checking Values](#checking-values)
    - [Operators](#operators)
    - [Sorting](#sorting)

## Introduction

A long list never goes in one response. Your API returns it one page at a time, and tells
the client how many pages there are and where the others are. `PaginatedResponse` is that
page: its items, its numbers and the links to the other pages.

The client also says what it wants of the list: the page, a text to search for, the fields
to return, and conditions such as `age >= 18`. `FilterOptions` holds what a request asks,
such as the filters sent in its query string, and `Filters` checks a value against its
conditions.

Here is the first page of a list of five users, two at a time:

```rust
use athenna::prelude::*;

let options = PaginationOptions { page: 0, limit: 2, resource_url: "/users".to_string() };
let page = PaginatedResponse::new(vec!["Ana", "Bia"], 5, &options);

assert_eq!(page.meta.total_pages, Some(3));
assert_eq!(page.links.next, "/users?page=1&limit=2");
```

The query builder of the database returns these pages already, with `paginate()` and
`cursor_paginate()`: see [Database: Pagination](../../database/guide/pagination.md).

## Paginating a List

`PaginatedResponse::new()` receives the items of the page, the size of the whole list,
and the options. Your code finds the items, such as with a query to the database, and the
response does the math. It implements `Serialize`, so you may send it as JSON. It looks like
this:

```json
{
  "meta": {
    "item_count": 2,
    "total_items": 5,
    "total_pages": 3,
    "current_page": 0,
    "items_per_page": 2,
    "has_next_page": true
  },
  "links": {
    "first": "/users?limit=2",
    "previous": "/users?page=0&limit=2",
    "next": "/users?page=1&limit=2",
    "last": "/users?page=2&limit=2"
  },
  "data": ["Ana", "Bia"]
}
```

### Pagination Options

| Field | Means | Default |
| --- | --- | --- |
| `page` | The page, starting at 0 | `0` |
| `limit` | How many items each page has. A limit of 0 is the same as 1 | `10` |
| `resource_url` | The address of the list, used in the links | `/` |

The pages start at 0, so the first page is `page=0`. You may give only the fields you need:

```rust
# use athenna::prelude::*;
let options = PaginationOptions { page: 1, ..PaginationOptions::default() };
let page = PaginatedResponse::new(vec![11], 11, &options);

assert_eq!(page.meta.items_per_page, 10);
assert_eq!(page.links.last.as_deref(), Some("/?page=1&limit=10"));
```

### The Numbers of a Page

The numbers are in `meta`, a `PaginationMeta`:

| Field | What it has |
| --- | --- |
| `item_count` | How many items this page has |
| `total_items` | How many items the whole list has, or `None` without a total |
| `total_pages` | How many pages there are, or `None` without a total |
| `current_page` | The page, starting at 0 |
| `items_per_page` | How many items each page has |
| `has_next_page` | Whether a page with items comes after this one |

`PaginationMeta` and `PaginationLinks` are not in the prelude. When you need their names,
they are in `athenna::common`:

```rust
# use athenna::prelude::*;
use athenna::common::PaginationMeta;

let options = PaginationOptions { page: 2, limit: 2, resource_url: "/users".to_string() };
let page = PaginatedResponse::new(vec!["Lima"], 5, &options);

let PaginationMeta { item_count, total_items, total_pages, current_page, .. } = page.meta;

assert_eq!((item_count, total_items, total_pages, current_page), (1, Some(5), Some(3), 2));
```

### The Links of a Page

The links are in `links`, a `PaginationLinks`. Each one has the `page` and the `limit` in
its query:

| Field | Goes to |
| --- | --- |
| `first` | The first page. It has only the `limit` |
| `previous` | The page before this one, or this one when it is the first |
| `next` | The page after this one, or this one when it is the last |
| `last` | The last page with items, or `None` without a total |

When the address already has a query, the links keep it:

```rust
# use athenna::prelude::*;
let options = PaginationOptions {
    page: 2,
    limit: 2,
    resource_url: "https://example.com/users?active=true".to_string(),
};
let page = PaginatedResponse::new(vec!["Lima"], 5, &options);

assert_eq!(page.links.first, "https://example.com/users?active=true&limit=2");
assert_eq!(page.links.previous, "https://example.com/users?active=true&page=1&limit=2");
assert_eq!(page.links.next, "https://example.com/users?active=true&page=2&limit=2");
assert_eq!(page.links.last.as_deref(), Some("https://example.com/users?active=true&page=2&limit=2"));
```

### Lists Without a Total

Counting a big table takes time, and some lists only need to know whether more items come.
`PaginatedResponse::without_total()` receives the items and whether a page comes after them,
as when your code read one item more than the page. The totals and the `last` link are `None`,
`null` in JSON:

```rust
# use athenna::prelude::*;
let options = PaginationOptions { page: 1, limit: 2, resource_url: "/users".to_string() };
let page = PaginatedResponse::without_total(vec!["Lima", "Rui"], true, &options);

assert_eq!(page.meta.total_items, None);
assert!(page.meta.has_next_page);
assert_eq!(page.links.next, "/users?page=2&limit=2");
assert_eq!(page.links.last, None);
```

### Changing the Items

`map()` changes each item, and keeps the numbers and the links. Use it to turn your models
into what the API shows:

```rust
# use athenna::prelude::*;
let page = PaginatedResponse::new(vec![1, 2], 2, &PaginationOptions::default());
let page = page.map(|id| format!("user {id}"));

assert_eq!(page.data, ["user 1", "user 2"]);
assert_eq!(page.meta.total_items, Some(2));
```

## Paginating With a Cursor

A page of a `PaginatedResponse` skips the items of the pages before it, so a deep page of a
big table is slow, and an item added while the client reads the list moves the others to the
next page. A cursor says where the page starts instead: after the last item of the page
before it. `CursorPaginatedResponse::new()` receives the items, the size of the list when it
was counted, and the cursors of the pages before and after it. Only the `limit` and the
`resource_url` of the options count:

```rust
# use athenna::prelude::*;
let options = PaginationOptions { limit: 2, resource_url: "/posts".to_string(), ..PaginationOptions::default() };
let page = CursorPaginatedResponse::new(vec!["a", "b"], Some(5), None, Some("eyJpZCI6Mn0".to_string()), &options);

assert_eq!(page.links.next.as_deref(), Some("/posts?cursor=eyJpZCI6Mn0&limit=2"));
assert_eq!(page.links.previous, None);
```

It looks like this in JSON:

```json
{
  "meta": {
    "item_count": 2,
    "total_items": 5,
    "items_per_page": 2,
    "next_cursor": "eyJpZCI6Mn0",
    "previous_cursor": null
  },
  "links": {
    "first": "/posts?limit=2",
    "previous": null,
    "next": "/posts?cursor=eyJpZCI6Mn0&limit=2"
  },
  "data": ["a", "b"]
}
```

| Field | What it has |
| --- | --- |
| `meta.item_count` | How many items this page has |
| `meta.total_items` | How many items the whole list has, or `None` without a total |
| `meta.items_per_page` | How many items each page has |
| `meta.next_cursor` | The cursor of the page after this one, or `None` when it is the last |
| `meta.previous_cursor` | The cursor of the page before this one, or `None` when it is the first |
| `links.first` | The first page. It has only the `limit` |
| `links.previous` | The page before this one, or `None` when it is the first |
| `links.next` | The page after this one, or `None` when it is the last |

`CursorPaginationMeta` and `CursorPaginationLinks` are in `athenna::common`, and `map()`
changes the items as on a `PaginatedResponse`.

## Filters

### Filter Options

`FilterOptions` is what a request asks of a list:

| Field | Means | Default |
| --- | --- | --- |
| `page` | The page, starting at 0 | `0` |
| `limit` | How many items each page has | `10` |
| `search` | A text to search for | empty |
| `select` | The fields to return. Empty means all of them | empty |
| `includes` | The relations to load | empty |
| `wheres` | The conditions that each item must meet. It is `where` in JSON | empty |
| `order_by` | How to sort the list | empty |

In JSON, the keys have the same names, but the conditions are in `where`. `where` is a word of
Rust, so the field is `wheres`. A key that is missing takes its default:

```json
{
  "page": 2,
  "search": "Ana",
  "select": ["id", "name"],
  "where": [{ "field": "status", "op": "=", "value": "active" }],
  "order_by": [{ "field": "created_at", "direction": "DESC" }]
}
```

You may read it with `Json::parse()`:

```rust
# use athenna::prelude::*;
let json = r#"{
    "page": 2,
    "search": "Ana",
    "where": [{ "field": "status", "op": "=", "value": "active" }],
    "order_by": [{ "field": "created_at", "direction": "DESC" }]
}"#;
let filters = Json::parse::<FilterOptions>(json).unwrap_or_default();

assert_eq!(filters.page, 2);
assert_eq!(filters.limit, 10);
assert_eq!(filters.wheres[0].op, WhereOperator::Equal);
assert_eq!(filters.order_by[0].direction, Direction::Desc);
```

`pagination()` returns the page and the limit as `PaginationOptions`, ready for a
[`PaginatedResponse`](#paginating-a-list). Its `resource_url` is `/`, so give it the address
of your list:

```rust
# use athenna::prelude::*;
let filters = FilterOptions { page: 3, limit: 20, ..FilterOptions::default() };
let options = PaginationOptions { resource_url: "/users".to_string(), ..filters.pagination() };

assert_eq!((options.page, options.limit), (3, 20));
assert_eq!(options.resource_url, "/users");
```

### Conditions

A `Where` is a condition on a field, such as `age >= 18`. It has three public fields:
`field`, `op` and `value`. You may create one with `Where::new()`:

```rust
# use athenna::prelude::*;
let adult = Where::new("age", WhereOperator::GreaterOrEqual, 18);

assert_eq!(adult.field, "age");
assert_eq!(adult.value, json!(18));
```

The `op` is a `WhereOperator`. In JSON, it is the text of the table:

| Operator | Text | The field is |
| --- | --- | --- |
| `WhereOperator::Equal` | `=` | The same value |
| `WhereOperator::NotEqual` | `!=` | Another value |
| `WhereOperator::Greater` | `>` | Larger |
| `WhereOperator::GreaterOrEqual` | `>=` | Larger or the same |
| `WhereOperator::Less` | `<` | Smaller |
| `WhereOperator::LessOrEqual` | `<=` | Smaller or the same |
| `WhereOperator::In` | `in` | One of the values of a list |
| `WhereOperator::NotIn` | `not_in` | None of the values of a list |
| `WhereOperator::Contains` | `contains` | A text that has another, in any case, or a list that has the value |
| `WhereOperator::NotContains` | `not_contains` | The opposite of `contains` |
| `WhereOperator::Between` | `between` | Between the two values of a list, both included |
| `WhereOperator::NotBetween` | `not_between` | Outside of the two values of a list |

### Checking Values

`Filters::matches()` checks if an object meets all the conditions, without a database. It
reads the first level of the object. A condition on a field that the object does not have
is ignored:

```rust
# use athenna::prelude::*;
let users = [
    json!({ "name": "Ana Lima", "age": 22, "status": "active" }),
    json!({ "name": "Bia", "age": 17, "status": "active" }),
    json!({ "name": "Lima", "age": 25, "status": "pending" }),
];
let wheres = [
    Where::new("status", WhereOperator::In, json!(["active", "trial"])),
    Where::new("age", WhereOperator::Between, json!([18, 30])),
];

let found: Vec<_> = users.iter().filter(|user| Filters::matches(user, &wheres)).collect();

assert_eq!(found, [&users[0]]);
assert!(Filters::matches(&users[1], &[Where::new("email", WhereOperator::Equal, "ana@example.com")]));
```

`Filters::compare()` compares one value with another. Numbers are compared by their value,
so `20` and `20.0` are the same. `>`, `>=`, `<` and `<=` work with two numbers or two texts.
For other values they are `false`, and a text is never converted to a number:

```rust
# use athenna::prelude::*;
assert!(Filters::compare(&json!(20), WhereOperator::Equal, &json!(20.0)));
assert!(Filters::compare(&json!(20), WhereOperator::Greater, &json!(19.5)));
assert!(Filters::compare(&json!("Ana Lima"), WhereOperator::Contains, &json!("lima")));
assert!(Filters::compare(&json!(["admin", "owner"]), WhereOperator::Contains, &json!("admin")));
assert!(!Filters::compare(&json!(20), WhereOperator::Greater, &json!("19")));
```

### Operators

| Method | Result |
| --- | --- |
| `Filters::operators()` | Every `WhereOperator`, in the order of the table |
| `Filters::is_operator(text)` | Whether a text is an operator, such as `not_in` |

`WhereOperator` is an [enum of Athenna](enums.md), so it converts from and to its text:

```rust
# use athenna::prelude::*;
assert_eq!(Filters::operators().len(), 12);
assert!(Filters::is_operator("not_in"));
assert!(!Filters::is_operator("like"));
assert_eq!("!=".parse::<WhereOperator>()?, WhereOperator::NotEqual);
assert_eq!(WhereOperator::GreaterOrEqual.to_string(), ">=");
# Ok::<(), Exception>(())
```

### Sorting

An `OrderBy` has the `field` to sort by and its `direction`. A `Direction` is
`Direction::Asc`, the default, or `Direction::Desc`. In JSON, they are `ASC` and `DESC`:

```rust
# use athenna::prelude::*;
let order = OrderBy { field: "created_at".to_string(), direction: Direction::Desc };

assert_eq!(order.direction.to_string(), "DESC");
assert_eq!(Direction::default(), Direction::Asc);
assert_eq!("ASC".parse::<Direction>()?, Direction::Asc);
# Ok::<(), Exception>(())
```

`Filters` only checks conditions. It does not sort a list, nor search for a text: they are
left to your code, such as the query to your database.
