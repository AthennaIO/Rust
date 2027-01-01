# Database: Pagination

> **TL;DR** `paginate()` receives the page, from 0, and the limit, and counts the rows at
> the same time; `.without_total()` counts nothing. For a big table or a feed,
> `cursor_paginate()` with the `.cursor()` of the client starts after the last row it saw.

- [Introduction](#introduction)
- [Paginating Query Results](#paginating-query-results)
    - [Pages From a Request](#pages-from-a-request)
    - [Pages Without a Total](#pages-without-a-total)
    - [The Largest Page](#the-largest-page)
- [Cursor Pagination](#cursor-pagination)
    - [The Order of a Cursor](#the-order-of-a-cursor)
- [Displaying Pagination Results](#displaying-pagination-results)
    - [Converting Results to JSON](#converting-results-to-json)
    - [Changing the Items](#changing-the-items)

## Introduction

A whole table never fits in one response once the application grows. The query builder reads
one page at a time, with the numbers of the list and the links to the other pages, and gives
you a [`PaginatedResponse`](../../common/guide/pagination.md), or a
`CursorPaginatedResponse`, which you may send to the client as JSON.

## Paginating Query Results

`paginate()` receives the page, starting at 0, and how many rows each page has. It replaces
the `limit()` and the `offset()` of the query. Always give it an `order_by()`, so a row stays
on the same page from one request to the next:

```rust no_run
use athenna::prelude::*;

# async fn example() -> Result<()> {
let page = Database::table("subscribers")
    .order_by("email")
    .paginate(0, 15)
    .resource_url("/subscribers")
    .await?;

for subscriber in &page.data {
    println!("{}", subscriber.get::<String>("email")?);
}

let total = page.meta.total_items;
let next = &page.links.next;
# Ok(())
# }
```

`.resource_url()` is the address of the links, as `/subscribers` or
`https://example.com/subscribers`, and `/` without it. `paginate_as::<T>()` decodes each row
into your type.

To know how many pages there are, `paginate()` counts the rows too, with a second query. The
two run at the same time, on two connections of the pool, or one after the other inside a
transaction.

### Pages From a Request

The page and the limit usually come from the query string of the request, as `?page=2&limit=20`.
[`ctx.request.filters()`](../../http/guide/requests.md#query-filters) reads them, as a
`FilterOptions`, and a function of your code receives them:

```rust no_run
# use athenna::prelude::*;
async fn subscribers(filters: &FilterOptions) -> Result<PaginatedResponse<Record>> {
    let page = Database::table("subscribers")
        .search(["email"], &filters.search)
        .order_by("email")
        .paginate(filters.page, filters.limit)
        .resource_url("/subscribers")
        .await?;

    Ok(page)
}
```

### Pages Without a Total

Counting a big table takes time, and a list with only "Previous" and "Next" does not need the
total. `.without_total()` counts nothing: the page reads one row more, to know whether another
page comes, and its totals and its `last` link are `None`:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let page = Database::table("events")
    .order_by("id")
    .paginate(3, 100)
    .without_total()
    .await?;

assert_eq!(page.meta.total_items, None);
# Ok(())
# }
```

### The Largest Page

A client may send any limit, as `?limit=1000000`. A limit above `database.max_limit`, 10,000
unless `DB_MAX_LIMIT` says another, is that maximum, and a limit of 0 is 1. When your code
chooses the limit, never a client, `.trusted()` takes it as it is:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let export = Database::table("events").order_by("id").paginate(0, 50_000).trusted().await?;
# Ok(())
# }
```

## Cursor Pagination

`paginate()` skips the rows of the pages before with `OFFSET`. On a deep page, PostgreSQL
still reads every row that it skips, and when a row is added while a client reads the list,
the others move to the next page, so a client may see one of them twice.

`cursor_paginate()` avoids both. Its page starts after the last row of the page before it,
which the cursor holds: the values of the order in that row. `.cursor()` receives the cursor
that the client sent, or `None` for the first page:

```rust no_run
# use athenna::prelude::*;
# async fn example(cursor: Option<String>) -> Result<()> {
let page = Database::table("posts")
    .order_by_desc("created_at")
    .order_by_desc("id")
    .cursor_paginate(15)
    .cursor(cursor)
    .resource_url("/posts")
    .await?;

let next = page.meta.next_cursor; // `None` on the last page
# Ok(())
# }
```

On page 500 of 15 rows, `paginate(500, 15)`, PostgreSQL reads and throws away 7,500 rows:

```sql
-- $1 is 15 and $2 is 7500.
SELECT * FROM "posts" ORDER BY "created_at" DESC, "id" DESC LIMIT $1 OFFSET $2
```

The cursor goes straight to the rows after it, with an index on the columns of the order. It
reads one row more, to know whether another page comes. Without the columns that it adds to
build the next cursor, the query is:

```sql
-- $1 and $2 are the values of the cursor, and $3 is 16.
SELECT * FROM "posts" WHERE ("created_at", "id") < ($1, $2) ORDER BY "created_at" DESC, "id" DESC LIMIT $3
```

Use a cursor for feeds, infinite scroll and big tables. It only knows the pages before and
after it, so use `paginate()` when the page shows the numbers of the pages. A cursor page
counts the rows as `paginate()` does, with `.without_total()` to count nothing, and has the
same [largest page](#the-largest-page).

### The Order of a Cursor

The `order_by()` says where a row is in the list, so the cursor needs one:

- Its columns are columns of the table, or aliases of `select()`, of numbers, texts, dates or
  uuids, and never `NULL`.
- Its last column is unique, as the primary key, so no two rows share a place:
  `order_by_desc("created_at").order_by_desc("id")`. Athenna cannot check this one: with a
  last column that is not unique, a row may be skipped or come twice.
- It has no `nulls_first()`, `nulls_last()`, raw SQL, JSON path or search.

A query without an order, or with one that the last rule refuses, fails with
`E_DATABASE_INVALID_SQL`, and so does a page where a row it reads has a `NULL`, a list or
JSON in a column of the order.

A cursor is not signed, so a client may write one. The filters of the query choose which rows
a client may see, never the cursor. A text that is not a cursor of this order gives the first
page, and never ends the transaction that the query is in.

## Displaying Pagination Results

### Converting Results to JSON

A page implements `Serialize`, so a route may send it as it is. Its JSON has the rows in
`data`, the numbers in `meta` and the links in `links`, as the
[pagination of common](../../common/guide/pagination.md#paginating-a-list) shows:

```json
{
  "meta": {
    "item_count": 15,
    "total_items": 45,
    "total_pages": 3,
    "current_page": 1,
    "items_per_page": 15,
    "has_next_page": true
  },
  "links": {
    "first": "/subscribers?limit=15",
    "previous": "/subscribers?page=0&limit=15",
    "next": "/subscribers?page=2&limit=15",
    "last": "/subscribers?page=2&limit=15"
  },
  "data": [{ "id": 16, "email": "ana@example.com" }]
}
```

A cursor page has `next_cursor` and `previous_cursor` in its `meta`, and the cursor in its
links, as `/posts?cursor=<next_cursor>&limit=15`.

### Changing the Items

`paginate_as::<T>()` and `cursor_paginate_as::<T>()` decode each row into your type, and
`map()` changes each item of the page, with the same numbers and links. Use them to send only
some fields of a row:

```rust no_run
# use athenna::prelude::*;
use serde::Deserialize;

#[derive(Deserialize)]
struct Subscriber {
    id: i64,
    email: String,
    token: String,
}

# async fn example() -> Result<()> {
let page = Database::table("subscribers")
    .order_by("email")
    .paginate_as::<Subscriber>(0, 15)
    .await?
    .map(|subscriber| json!({ "id": subscriber.id, "email": subscriber.email }));
# Ok(())
# }
```
