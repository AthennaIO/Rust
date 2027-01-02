# Database: Query Builder

> **TL;DR** `Database::table("users")` starts a query, `filter(col("votes").ge(100))` keeps
> the rows that match, and a method that reads, as `find_many()`, runs it. Conditions
> combine with `&`, `|` and `!`, every value goes apart from the SQL, and `to_sql()` shows
> what a query sends without running it.

- [Introduction](#introduction)
- [Running Queries](#running-queries)
    - [Retrieving Rows](#retrieving-rows)
    - [Aggregates](#aggregates)
    - [Chunking and Streaming](#chunking-and-streaming)
- [Select Statements](#select-statements)
- [Conditions](#conditions)
    - [Comparing Columns and Values](#comparing-columns-and-values)
    - [Combining Conditions](#combining-conditions)
    - [Lists and Ranges](#lists-and-ranges)
    - [Subqueries and Exists](#subqueries-and-exists)
    - [JSON Columns](#json-columns)
    - [Searching Text](#searching-text)
    - [Full-Text Search](#full-text-search)
- [Ordering, Grouping, Limit and Offset](#ordering-grouping-limit-and-offset)
- [Conditional Clauses](#conditional-clauses)
- [Joins](#joins)
- [Raw Expressions](#raw-expressions)
- [Inserts](#inserts)
    - [Upserts](#upserts)
- [Updates](#updates)
    - [JSON Columns in Updates](#json-columns-in-updates)
- [Deletes](#deletes)
- [Connections and Transactions](#connections-and-transactions)
    - [Pessimistic Locking](#pessimistic-locking)
    - [Locks by Name](#locks-by-name)
- [Limiting the Time of a Query](#limiting-the-time-of-a-query)
- [Debugging](#debugging)

## Introduction

Most of what an application does with its database is to read and write rows: the last
orders, how many users signed up today, the sessions that expired. The query builder writes
that SQL for you, a method at a time, and sends every value apart from the text, so a value
never becomes SQL. It runs on the same connections, replicas and transactions as
[raw SQL](database.md#running-sql-queries).

`Database::table()` starts a query of a table. Each method adds a part to it, and a method
that reads, as `find_many()`, runs it. Here are the ten newest active users, as a type of
`#[derive(Deserialize)]`:

```rust no_run
use athenna::prelude::*;
use serde::Deserialize;

#[derive(Deserialize)]
struct User {
    id: i64,
    name: String,
    email: String,
}

# async fn example() -> Result<()> {
let users = Database::table("users")
    .filter(col("active").eq(true) & col("votes").gt(100))
    .order_by_desc("created_at")
    .limit(10)
    .find_many_as::<User>()
    .await?;
# Ok(())
# }
```

A query is a plain value: you may keep it, return it from a function and clone it. Nothing
reaches the database before a method that runs it, and that method takes the query, so clone
it to run it twice:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let active = Database::table("users").filter(col("active").eq(true));

let total = active.clone().count().await?;
let users = active.order_by("id").limit(20).find_many().await?;
# Ok(())
# }
```

## Running Queries

### Retrieving Rows

A row is a [`Record`](database.md#reading-rows), as with `Database::raw()`. `find()`,
`find_or_fail()` and `find_many()` each have a twin that ends in `_as`, which decodes the rows
into your type:

| Method | What it returns |
| --- | --- |
| `find()` | The first row, or `None` |
| `find_or_fail()` | The first row, or `E_NOT_FOUND_DATA_ERROR`, a 404 in a request |
| `find_or(function)` | The first row, or what the function gives when no row matches |
| `find_many()` | Every row, `Vec<Record>` |
| `find_as::<T>()`, `find_or_fail_as::<T>()`, `find_many_as::<T>()` | The rows as your type |
| `exists()` | Whether any row matches |
| `pluck::<T>(column)` | One column of the first row, or `None` |
| `pluck_many::<T>(column)` | One column of every row, `Vec<T>` |

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let user = Database::table("users").filter(col("id").eq(7)).find_or_fail().await?;
let name: String = user.get("name")?;

let email: Option<String> = Database::table("users")
    .filter(col("name").eq("Ana"))
    .pluck("email")
    .await?;

let titles: Vec<String> = Database::table("posts")
    .filter(col("featured").eq(true))
    .pluck_many("title")
    .await?;
# Ok(())
# }
```

In a route, `find_or_fail()` is all you need for a missing row: its error is a 404, and the
`?` ends the route there. Use an `Option` as the type of `pluck()` when the column may be
`NULL`.

### Aggregates

`count()` returns a `u64` and `avg()` an `Option<f64>`. `sum()`, `min()` and `max()` return
an `Option` of the type you ask for, and `None` when no row has a value:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let users: u64 = Database::table("users").count().await?;
let highest: Option<i64> = Database::table("users").max("votes").await?;
let rating: Option<f64> = Database::table("reviews").avg("stars").await?;

let sold: Option<i64> = Database::table("orders")
    .filter(col("status").eq("paid"))
    .sum("quantity")
    .await?;
# Ok(())
# }
```

| Method | What it counts |
| --- | --- |
| `count()` | The rows. With `group_by()`, the groups; with `limit()`, at most the limit |
| `count_column(column)` | The rows whose column is not `NULL` |
| `count_distinct(column)` | The different values of the column |
| `avg(column)`, `avg_distinct(column)` | The average of the values, or of the different ones |
| `sum(column)`, `sum_distinct(column)` | The sum of the values, or of the different ones |
| `min(column)`, `max(column)` | The lowest and the highest value |

PostgreSQL sums a `bigint` as a `numeric`, which an `i64` reads, and a `String` too, with
every digit.

### Chunking and Streaming

A loop over thousands of rows should not keep them all in memory. `chunk_by_id()` reads them
in groups, in the order of a key that is unique and never `NULL`, as `id`. Each group starts
after the last key of the one before it, so the loop may change or delete the rows that it
reads:

```rust no_run
# use athenna::prelude::*;
use athenna::common::stream::TryStreamExt;

# async fn example() -> Result<()> {
let mut groups = Database::table("users")
    .filter(col("active").eq(false))
    .chunk_by_id(100, "id");

while let Some(users) = groups.try_next().await? {
    let ids: Vec<i64> = users.iter().map(|user| user.get("id")).collect::<Result<_, _>>()?;

    Database::table("users")
        .filter(col("id").is_in(ids))
        .update(json!({ "archived": true }))
        .await?;
}
# Ok(())
# }
```

`lazy_by_id()` takes the same arguments and gives one row at a time, while it still reads a
group at a time. `chunk_by_id_desc()` and `lazy_by_id_desc()` go from the highest key to the
lowest, and each of the four has a twin that ends in `_as`:

```rust no_run
# use athenna::prelude::*;
# use athenna::common::stream::TryStreamExt;
# use serde::Deserialize;
#[derive(Deserialize)]
struct User {
    id: i64,
    email: String,
}

# async fn example() -> Result<()> {
let mut newest_first = Database::table("users").lazy_by_id_desc_as::<User>(500, "id");

while let Some(user) = newest_first.try_next().await? {
    println!("{}: {}", user.id, user.email);
}
# Ok(())
# }
```

The `limit()` of the query caps how many rows the loop reads, and its `offset()` skips rows
before the first group.

## Select Statements

A query reads every column, unless `select()` says which ones. A name may have its table, as
`users.email`, and an alias, as `users.email as contact`. Calls add up:

```rust
# use athenna::prelude::*;
let query = Database::table("users").select(["id", "users.email as contact"]).select(["name"]);

assert_eq!(
    query.to_sql()?.sql(),
    r#"SELECT "id", "users"."email" AS "contact", "name" FROM "users""#
);
# Ok::<(), Exception>(())
```

An aggregate is a `col()` with its function, and `alias()` names it in the rows. A list holds
names or columns, so write each name as a `col()` to mix them:

```rust
# use athenna::prelude::*;
let totals = Database::table("orders")
    .select([col("user_id"), col("total").sum().alias("lifetime_total")])
    .group_by(["user_id"]);

assert_eq!(
    totals.to_sql()?.sql(),
    r#"SELECT "user_id", sum("total") AS "lifetime_total" FROM "orders" GROUP BY "user_id""#
);
# Ok::<(), Exception>(())
```

For an expression, `select_raw()` takes SQL with a `?` for each value, as in
[raw expressions](#raw-expressions). `from()` reads another table, with an optional alias, and
`from_raw()` reads from an expression, as a function that returns rows:

```rust
# use athenna::prelude::*;
let taxes = Database::table("orders")
    .select(["id"])
    .select_raw(raw("total * ? AS with_taxes").bind(1.1));

let days = Database::table("days").from_raw(raw("generate_series(1, ?) AS day").bind(7));
```

> [!WARNING]
> Athenna quotes every name and refuses one that is not a name, so a column never carries
> SQL. A column that comes from a request may still show what a client should not read, or
> sort by it: check it against a list of the columns you allow first.

## Conditions

### Comparing Columns and Values

`filter()` keeps the rows that match a condition. Write a condition with `col()` and one of
its methods:

```rust
# use athenna::prelude::*;
let query = Database::table("users").filter(col("votes").ge(100));

assert_eq!(query.to_sql()?.sql(), r#"SELECT * FROM "users" WHERE "votes" >= $1"#);
# Ok::<(), Exception>(())
```

| Method | SQL |
| --- | --- |
| `eq`, `ne` | `=`, `<>`; `eq(None)` is `IS NULL` and `ne(None)` is `IS NOT NULL` |
| `lt`, `le`, `gt`, `ge` | `<`, `<=`, `>`, `>=` |
| `like`, `ilike` | `LIKE`, where the case counts, and `ILIKE`, where it does not |
| `starts_with`, `ends_with`, `contains` | `ILIKE`, with the `%` and the `_` of the text escaped |
| `is_in`, `is_not_in` | In a list or a subquery, or not |
| `between`, `not_between` | `BETWEEN .. AND ..`, both ends included |
| `is_null`, `is_not_null` | `IS NULL`, `IS NOT NULL` |

What a method receives is a value, so a text there is a value too. To compare two columns,
write the other one with `col()` as well:

```rust
# use athenna::prelude::*;
let edited = Database::table("posts").filter(col("updated_at").gt(col("created_at")));

assert_eq!(
    edited.to_sql()?.sql(),
    r#"SELECT * FROM "posts" WHERE "updated_at" > "created_at""#
);
# Ok::<(), Exception>(())
```

In a `like()`, `%` is any text and `_` any character. For a text that a user typed, use
`starts_with()`, `ends_with()` or `contains()` instead: they ignore the case, and the `%` and
the `_` of the text are only themselves, so the text never becomes a pattern.

In SQL, a row whose column is `NULL` is neither equal nor different from a value, so
`col("team_id").ne(2)` leaves it out. To keep it, say so:

```rust
# use athenna::prelude::*;
let others = Database::table("users").filter(col("team_id").ne(2) | col("team_id").is_null());
```

For an operator that has no method, as the regular expressions of PostgreSQL, write the
condition in SQL with [`raw()`](#raw-expressions):

```rust
# use athenna::prelude::*;
let pattern = "^ana";
let users = Database::table("users").filter(raw("email ~* ?").bind(pattern));
```

### Combining Conditions

`&` is `AND`, `|` is `OR` and `!` is `NOT`. They group as in Rust, where `&` comes before
`|`, as `AND` comes before `OR` in SQL, and parentheses group them as you write them:

```rust
# use athenna::prelude::*;
let posts = Database::table("posts")
    .filter(col("published").eq(true))
    .filter(col("status").eq("featured") | (col("votes").ge(50) & col("draft").eq(false)));

assert_eq!(
    posts.to_sql()?.sql(),
    r#"SELECT * FROM "posts" WHERE "published" = $1 AND ("status" = $2 OR ("votes" >= $3 AND "draft" = $4))"#
);
# Ok::<(), Exception>(())
```

The calls of `filter()` join with `AND`, and each one is a group of its own, so an `|` in one
never escapes the others. A condition is a value, so you may name it, pass it to a function
and build it in a loop:

```rust
# use athenna::prelude::*;
let staff = col("role").eq("admin") | col("role").eq("owner");
let query = Database::table("users").filter(col("active").eq(true) & staff);
```

A search form usually leaves some fields empty. `eq_if_some()` and `contains_if_some()` give
a condition only when there is a value, and `filter()` skips a `None`, so an empty form lists
every row:

```rust
# use athenna::prelude::*;
let role: Option<String> = Some("admin".to_string());
let name: Option<String> = None;

let users = Database::table("users")
    .filter(col("role").eq_if_some(role))
    .filter(col("name").contains_if_some(name));

assert_eq!(users.to_sql()?.sql(), r#"SELECT * FROM "users" WHERE "role" = $1"#);
# Ok::<(), Exception>(())
```

### Lists and Ranges

`is_in()` and `is_not_in()` take an array, a `Vec` or a slice. An empty `is_in()` matches no
row, and an empty `is_not_in()` matches every row:

```rust
# use athenna::prelude::*;
let ids = vec![3, 7, 42];

let users = Database::table("users").filter(col("id").is_in(ids));
let posts = Database::table("posts").filter(col("status").is_not_in(["draft", "archived"]));
```

`between()` includes both ends, which may be values or columns:

```rust
# use athenna::prelude::*;
let some = Database::table("users").filter(col("votes").between(1, 100));
let outside = Database::table("patients").filter(col("weight").not_between(col("min_weight"), col("max_weight")));
```

### Subqueries and Exists

A query may go where a condition expects a list, as in `is_in()`, or a value, when it reads
one column of one row:

```rust
# use athenna::prelude::*;
let following = Database::table("follows")
    .select(["followed_id"])
    .filter(col("follower_id").eq(7));

let feed = Database::table("posts").filter(col("user_id").is_in(following));

let largest = Database::table("orders").select([col("total").max()]);
let biggest_orders = Database::table("orders").filter(col("total").eq(largest));
```

`exists()` keeps the rows for which the subquery has a row, and the subquery reads the columns
of the outer one with `col()`. Here are the users with an order, and the ones without:

```rust
# use athenna::prelude::*;
let orders = Database::table("orders").filter(col("orders.user_id").eq(col("users.id")));

let customers = Database::table("users").filter(exists(orders.clone()));
let prospects = Database::table("users").filter(!exists(orders));
```

To read a subquery as a column, name it with `alias()`. This one gives each user the count of
their posts:

```rust
# use athenna::prelude::*;
let posts = Database::table("posts")
    .select([col("*").count()])
    .filter(col("posts.user_id").eq(col("users.id")));

let users = Database::table("users").select(["name"]).select([posts.alias("posts_count")]);
```

### JSON Columns

A name with `->` reads inside a JSON column, and a number reads an item of an array:

```rust
# use athenna::prelude::*;
let english = Database::table("users").filter(col("options->language").eq("en"));
let first = Database::table("users").filter(col("options->languages->0").eq("en"));
let mentions = Database::table("users").filter(col("options->notifications->mentions").eq(true));
```

A number, a `bool`, a list or an object compares with the JSON value, so `eq(20)` does not
match the text `"20"`, and `lt()`, `le()`, `gt()`, `ge()` and `between()` with a number only
compare numbers. A text compares with the text of the value, as `like()` does, so
`eq("20")` matches the number 20 too. A missing key and a JSON `null` are `NULL`, so they
match `is_null()` and no comparison.

`*` asks whether one item of an array matches, with `eq()`, `ne()`, `lt()`, `le()`, `gt()`
or `ge()` and a value:

```rust
# use athenna::prelude::*;
let admins = Database::table("users").filter(col("meta->roles->*->name").eq("admin"));
```

A JSON path also works in `select()`, `order_by()` and `group_by()`, where it reads the text
of the value.

### Searching Text

`search()` keeps the rows where one of the fields has the text, ignoring the case, as a group
of `contains()`. An empty text adds nothing, so it fits the box of a search:

```rust
# use athenna::prelude::*;
let term = "ana";
let users = Database::table("users").filter(col("active").eq(true)).search(["name", "email"], term);

assert_eq!(
    users.to_sql()?.sql(),
    r#"SELECT * FROM "users" WHERE "active" = $1 AND ("name" ILIKE $2 OR "email" ILIKE $3)"#
);
# Ok::<(), Exception>(())
```

`unaccent()` after it ignores the accents too, so `cafe` finds `Café`, and on a condition it
does the same for a `like()`, a `contains()` and the others. It needs the extension `unaccent`
of PostgreSQL, `CREATE EXTENSION IF NOT EXISTS unaccent`:

```rust
# use athenna::prelude::*;
let users = Database::table("users").search(["name"], "cafe").unaccent();
let places = Database::table("places").filter(col("name").contains("cafe").unaccent());
```

### Full-Text Search

A `contains()` over a big text is slow, and it cannot say which rows match best. For the
search of articles or posts, `full_text()` matches the rows whose columns have the words of
the text, as words, not as a piece of text. It is a condition for `filter()`, and an order
for `order_by()`, with the most relevant rows first:

```rust
# use athenna::prelude::*;
let search = full_text(["title", "body"], "query builder");

let articles = Database::table("articles").filter(search.clone()).order_by(search).limit(10);
```

PostgreSQL splits the text in the words of a language, `english` unless you say another, and
finds "run" in "running". A GIN index on the same expression makes the search fast:

```sql
CREATE INDEX articles_search ON articles USING GIN
    ((to_tsvector('english', coalesce(title, '')) || to_tsvector('english', coalesce(body, ''))));
```

These methods change how PostgreSQL reads the text:

| Method | What it does |
| --- | --- |
| `language(name)` | The text search configuration: `english`, `portuguese`, or `simple`, which keeps each word as it is |
| `phrase()` | The words next to each other, in order |
| `websearch()` | As a search engine: quotes make a phrase, `or` joins two words, and `-` leaves a word out |
| `relevance()` | How well each row matches, as a number that you may select |

```rust
# use athenna::prelude::*;
let search = full_text(["title", "body"], "\"query builder\" -java").websearch();

let articles = Database::table("articles")
    .select(["title"])
    .select([search.relevance().alias("score")])
    .filter(search.clone())
    .order_by(search)
    .limit(10);
```

## Ordering, Grouping, Limit and Offset

`order_by()` sorts from the smallest and `order_by_desc()` from the largest. Calls add up, so
the second one breaks the ties of the first:

```rust
# use athenna::prelude::*;
let users = Database::table("users").order_by_desc("created_at").order_by("name");

assert_eq!(
    users.to_sql()?.sql(),
    r#"SELECT * FROM "users" ORDER BY "created_at" DESC, "name" ASC"#
);
# Ok::<(), Exception>(())
```

`latest()` and `oldest()` sort by a date, the newest or the oldest first, which covers most
feeds and logs. `nulls_first()` and `nulls_last()` place the `NULL`s of the order just before
them, and `order_by_raw()` sorts by an expression, with its direction in the text:

```rust
# use athenna::prelude::*;
let logins = Database::table("logins").latest("created_at").limit(10);
let ranking = Database::table("users").order_by_desc("score").nulls_last();
let threads = Database::table("threads").order_by_raw("coalesce(replied_at, created_at) DESC");
let shuffled = Database::table("quotes").order_by_raw("random()");
```

`group_by()` gives one row for each group of rows with the same values, and `having()` keeps
the groups that match a condition. In `having()`, write the aggregate again instead of its
alias, which PostgreSQL does not see there:

```rust
# use athenna::prelude::*;
let busy = Database::table("orders")
    .select([col("user_id"), col("*").count().alias("orders")])
    .group_by(["user_id"])
    .having(col("*").count().gt(100));

assert_eq!(
    busy.to_sql()?.sql(),
    r#"SELECT "user_id", count(*) AS "orders" FROM "orders" GROUP BY "user_id" HAVING count(*) > $1"#
);
# Ok::<(), Exception>(())
```

`group_by_raw()` and `having_raw()` take SQL, as `group_by_raw("created_at::date")`.

`limit()` says how many rows a query reads at most, and `offset()` how many it skips first:

```rust
# use athenna::prelude::*;
let third_page = Database::table("users").order_by("id").offset(40).limit(20);
```

To read a page of a list with its numbers and its links, use `paginate()` instead, in
[Database: Pagination](pagination.md).

## Conditional Clauses

Some parts of a query only apply in some cases, as a filter that a request may send.
`when()` changes the query when a condition is true, and `when_some()` when an `Option` has a
value, which its function receives:

```rust
# use athenna::prelude::*;
let only_verified = true;
let per_page: Option<u64> = Some(25);

let users = Database::table("users")
    .when(only_verified, |query| query.filter(col("email_verified_at").is_not_null()))
    .when_some(per_page, |query, limit| query.limit(limit));
```

When several queries share the same conditions, write a function that receives a
`QueryBuilder` and returns it:

```rust no_run
# use athenna::prelude::*;
fn published(query: QueryBuilder) -> QueryBuilder {
    query.filter(col("published").eq(true) & col("published_at").is_not_null())
}

# async fn example() -> Result<()> {
let latest = published(Database::table("posts")).latest("published_at").limit(10);
let mine = published(Database::table("posts")).filter(col("user_id").eq(7)).count().await?;
# Ok(())
# }
```

## Joins

`join()` joins a table, a name with an optional alias, on a condition, the same as the one of
`filter()`. It is an `INNER JOIN`, so a row without a match in the other table is left out;
`left_join()` keeps it, with `NULL` in the columns of the other table:

```rust
# use athenna::prelude::*;
let lines = Database::table("orders as o")
    .join("users as u", col("u.id").eq(col("o.user_id")))
    .left_join("refunds as r", col("r.order_id").eq(col("o.id")) & col("r.status").eq("approved"))
    .select(["o.id", "u.email", "r.amount as refunded"]);
```

| Method | SQL |
| --- | --- |
| `join(table, on)` | `INNER JOIN` |
| `left_join(table, on)`, `left_outer_join(table, on)` | `LEFT JOIN`, `LEFT OUTER JOIN` |
| `right_join(table, on)`, `right_outer_join(table, on)` | `RIGHT JOIN`, `RIGHT OUTER JOIN` |
| `full_outer_join(table, on)` | `FULL OUTER JOIN` |
| `cross_join(table)` | `CROSS JOIN`: every row with every row, without a condition |
| `join_raw(sql)` | A join written in SQL, with a `?` for each value |

`join_raw()` writes what the others do not, as a `LATERAL` join with the three last rents of
each user:

```rust
# use athenna::prelude::*;
let users = Database::table("users").join_raw(
    raw("JOIN LATERAL (SELECT * FROM rents WHERE rents.user_id = users.id ORDER BY id DESC LIMIT ?) AS r ON TRUE")
        .bind(3),
);
```

## Raw Expressions

Sometimes a query needs SQL that the query builder does not write, as a window function or
an operator of an extension. `raw()` is a piece of SQL with a `?` for each value of `bind()`,
and it goes where the query expects a condition, a column, an order, a group, a join, a table
or a value of a write:

| Method | Takes |
| --- | --- |
| `filter(raw(..))`, `having_raw(..)` | A condition |
| `select_raw(..)` | A column |
| `order_by_raw(..)`, `group_by_raw(..)` | An order, a group |
| `join_raw(..)`, `from_raw(..)` | A join, a table |
| `set(column, raw(..))` | The value of a column in a [write](#inserts) |

```rust
# use athenna::prelude::*;
let (multiplier, minimum) = (1.5, 1000);

let ranked = Database::table("players")
    .select(["name"])
    .select_raw("rank() OVER (ORDER BY score DESC) AS position")
    .filter(raw("score * ? > ?").bind(multiplier).bind(minimum) & col("active").eq(true));

assert_eq!(
    ranked.to_sql()?.sql(),
    r#"SELECT "name", rank() OVER (ORDER BY score DESC) AS position FROM "players" WHERE (score * $1 > $2) AND "active" = $3"#
);
# Ok::<(), Exception>(())
```

A `raw()` condition combines with the others with `&`, `|` and `!`. Its text is a
`&'static str`, so a value of a user never gets into it by accident. To build the text while
the program runs, from values that you trust, wrap it in `RawSql::unchecked()`:

```rust
# use athenna::prelude::*;
let latest = true;
let function = if latest { "max" } else { "min" };

let at = Database::table("posts")
    .select_raw(raw(RawSql::unchecked(format!("{function}(created_at) AS at"))));
```

## Inserts

`create()` inserts one row: a struct that implements `Serialize`, or a `json!` object. A
column that the row does not have takes its default, and the row comes back as the database
wrote it, with its id and its defaults:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let user = Database::table("users")
    .create(json!({ "name": "Ana", "email": "ana@example.com" }))
    .await?;

let id: i64 = user.get("id")?;
# Ok(())
# }
```

`create_many()` inserts a list of rows, and returns them. A long list goes in one `INSERT`
for each thousand rows, inside a transaction, so every row is written or none:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let users = Database::table("users")
    .create_many(json!([
        { "name": "Ana", "votes": 0 },
        { "name": "Lima", "votes": 3 },
    ]))
    .await?;
# Ok(())
# }
```

`set()` after them writes a column with an expression, as `now()`, instead of a value:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let post = Database::table("posts")
    .create(json!({ "title": "Hello" }))
    .set("published_at", raw("now()"))
    .await?;
# Ok(())
# }
```

Two methods insert only when the row is not there yet, as the filters of the query say:

| Method | When a row matches the filters |
| --- | --- |
| `create_or_ignore(row)` | Inserts nothing and returns `None`, also when the insert hits a unique index |
| `create_or_first(row)` | Returns that row. When another request inserts it at the same time, returns its row |

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let tag = Database::table("tags")
    .filter(col("slug").eq("rust"))
    .create_or_first(json!({ "slug": "rust", "name": "Rust" }))
    .await?;
# Ok(())
# }
```

### Upserts

`upsert()` inserts the rows, and changes the ones that are already in the table, in one
statement for each thousand rows. The first argument is the rows, the second the columns that find a row that is
already there, and the third the columns to change in it:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let changed = Database::table("flights")
    .upsert(
        json!([
            { "departure": "Lima", "destination": "Quito", "price": 99 },
            { "departure": "Quito", "destination": "Lima", "price": 150 },
        ]),
        ["departure", "destination"],
        ["price"],
    )
    .await?;
# Ok(())
# }
```

The columns of the second argument need a unique index. It returns how many rows were
inserted or changed, and with no column to change, a row that is there stays as it was.

`create_or_update()` changes the first row that matches the filters, or inserts the row when
none does, and returns it. It tries the `UPDATE` first and inserts only when no row matched,
so without a unique index on the columns of the filters, two requests at the same time may
both insert. When another request changes the row at the same time, it waits for it, then
locks the row in a transaction and changes it. Prefer
`upsert()` when you need one atomic statement:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let user = Database::table("users")
    .filter(col("email").eq("ana@example.com"))
    .create_or_update(json!({ "email": "ana@example.com", "name": "Ana" }))
    .await?;
# Ok(())
# }
```

## Updates

`update()` changes the rows that match the filters, and returns them as they are after the
change. `set()` after it writes a column with an expression, another column or a subquery:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let changed = Database::table("posts")
    .filter(col("id").eq(7))
    .update(json!({ "title": "Hello" }))
    .set("edited_at", raw("now()"))
    .set("score", raw("score * ?").bind(2))
    .await?;
# Ok(())
# }
```

For a counter or a balance, `increment()` and `decrement()` add to the column in the
database, so two requests at the same time both count. They return how many rows changed:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
Database::table("posts").filter(col("id").eq(7)).increment("views", 1).await?;
Database::table("stock").filter(col("id").eq(7)).decrement("quantity", 2).await?;
# Ok(())
# }
```

### JSON Columns in Updates

`merge_json()` merges the keys of an object into a JSON column, in one `UPDATE`: each key
replaces its value, the other keys stay, and two merges at the same time both stay.
`increment_json()` and `decrement_json()` change a number at a JSON path, where a missing key
counts as `0`:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
Database::table("users")
    .filter(col("id").eq(7))
    .merge_json("options", json!({ "theme": "dark" }))
    .await?;

Database::table("posts")
    .filter(col("id").eq(7))
    .increment_json("meta->stats->views", 1)
    .await?;
# Ok(())
# }
```

The three go after an `update()` too, to change a JSON column in the same statement as the
other columns:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
Database::table("plans")
    .filter(col("id").eq(7))
    .update(json!({ "used_at": "2027-01-01T10:00:00Z" }))
    .decrement_json("meta->credits", 5)
    .await?;
# Ok(())
# }
```

## Deletes

`delete()` removes the rows that match the filters, and returns how many:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let removed = Database::table("sessions").filter(col("expires_at").lt(raw("now()"))).delete().await?;
# Ok(())
# }
```

Without a filter, every row of the table goes. To empty a table, `Database::truncate()` is
faster, as in [inspecting your databases](database.md#inspecting-your-databases).

## Connections and Transactions

A query runs on the default connection. `Database::connection()` gives another one by its
name, with the same `table()`:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let signups = Database::connection("reports")?
    .table("events")
    .filter(col("kind").eq("signup"))
    .count()
    .await?;
# Ok(())
# }
```

Inside `Database::transaction()`, every query joins the transaction, in the functions that it
calls too, so they all commit or roll back together:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
Database::transaction(async || {
    Database::table("accounts").filter(col("id").eq(1)).decrement("balance", 25).await?;
    Database::table("accounts").filter(col("id").eq(2)).increment("balance", 25).await?;
    Database::table("transfers").create(json!({ "from_id": 1, "to_id": 2, "amount": 25 })).await?;

    Ok::<(), Exception>(())
})
.await?;
# Ok(())
# }
```

With a transaction of `Database::start_transaction()`, write its queries with `trx.table()`.
When the connection has [read replicas](database.md#read-and-write-connections), a read goes
to one of them, and `use_write_connection()` sends it to the primary instead.

### Pessimistic Locking

When two requests read and then change the same row, as a balance, one of them may write over
the other. Inside a transaction, `for_update()` locks the rows that a query reads until the
transaction ends: another transaction that writes, deletes or locks them waits:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
Database::transaction(async || {
    let stock = Database::table("stock").filter(col("id").eq(7)).for_update().find_or_fail().await?;
    let quantity: i32 = stock.get("quantity")?;

    if quantity > 0 {
        Database::table("stock").filter(col("id").eq(7)).decrement("quantity", 1).await?;
    }

    Ok::<(), Exception>(())
})
.await?;
# Ok(())
# }
```

A query that locks reads from the primary. Outside a transaction, its lock ends with the
query, so it protects nothing.

| Method | What it does |
| --- | --- |
| `for_update()` | Locks the rows against writes, deletes and other locks |
| `for_no_key_update()` | The same, but a row of another table may point to them meanwhile, as a new order of a locked customer |
| `for_share()` | Locks the rows against writes; other transactions may still read them and lock them with `for_share()` |
| `skip_locked()` | Leaves out the rows that another transaction locked, instead of waiting |
| `no_wait()` | Fails at once when a row is locked, instead of waiting |
| `lock_only(tables)` | Locks only the rows of these tables of a join, by their alias |

`skip_locked()` lets each worker take different rows of a queue. Without another lock method,
it locks for update:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let next = Database::table("jobs")
    .select(["id"])
    .filter(col("reserved_at").is_null())
    .order_by("id")
    .limit(1)
    .skip_locked();

Database::table("jobs")
    .filter(col("id").eq(next))
    .update(json!({ "reserved_at": "2027-01-01T10:00:00Z" }))
    .await?;
# Ok(())
# }
```

### Locks by Name

A lock of a row needs the row. To make two requests that check and then create, as two
bookings of the same time, run one after the other, `Database::lock()` runs a function while
it holds a lock of a name, among every process and server of the database. The lock ends when
the function ends, with an `Err` too:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let booking = Database::lock("bookings:7", async || {
    let taken = Database::table("bookings")
        .filter(col("professional_id").eq(7) & col("starts_at").eq("2027-01-04T10:00:00Z"))
        .use_write_connection()
        .exists()
        .await?;

    if taken {
        return Ok(None);
    }

    Database::table("bookings")
        .create(json!({ "professional_id": 7, "starts_at": "2027-01-04T10:00:00Z" }))
        .await
        .map(Some)
})
.timeout(5.seconds())
.await?;
# Ok(())
# }
```

Without `.timeout()`, the wait lasts until the lock is free; past it, the lock fails with
`E_LOCK_TIMEOUT_ERROR`. The function runs outside the transaction of the lock, so open a
transaction inside it for all or nothing. The name is in the error of the timeout, so never
build it from a secret.

## Limiting the Time of a Query

A report over a whole table may take minutes, and hold a connection all that time.
`.timeout()` gives a query the most time that PostgreSQL may take to run it. Past it, the
query stops with `E_QUERY_TIMEOUT`:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let report = Database::table("orders")
    .select_raw("date_trunc('month', created_at) AS month, sum(total) AS total")
    .group_by(["month"])
    .timeout(5.seconds())
    .find_many()
    .await?;
# Ok(())
# }
```

It replaces the `statement_timeout` of the connection for this query only, and nothing of it
stays in the connection after. Inside a transaction, a query that stops ends the transaction,
as any error does. The count of `paginate()` and each group of `chunk_by_id()` have the
timeout too, and so does `Database::raw(..).timeout(..)`. A statement that PostgreSQL runs
outside a transaction, as `VACUUM`, refuses it.

## Debugging

`to_sql()` gives the SQL that a query sends, with `$1`, `$2` for the values, and the values,
without running it:

```rust
# use athenna::prelude::*;
let statement = Database::table("users").filter(col("votes").gt(100)).to_sql()?;

assert_eq!(statement.sql(), r#"SELECT * FROM "users" WHERE "votes" > $1"#);
assert_eq!(statement.values().len(), 1);
# Ok::<(), Exception>(())
```

`create()` and `update()` have it too, before `.await`:

```rust
# use athenna::prelude::*;
let statement = Database::table("users").create(json!({ "name": "Ana" })).to_sql()?;

assert_eq!(statement.sql(), r#"INSERT INTO "users" ("name") VALUES ($1) RETURNING *"#);
# Ok::<(), Exception>(())
```

Every query that runs also goes to the functions of
[`Database::listen()`](database.md#listening-for-query-events), with its SQL and its time,
never its values.
