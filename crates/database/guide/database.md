# Database: Getting Started

> **TL;DR** Turn on the feature `postgres` and run your SQL with `Database::raw()`, where
> each `?` is a value sent apart from the text. `Database::transaction()` commits or rolls
> back by itself, and each test leaves the database as it was.

- [Introduction](#introduction)
- [Configuration](#configuration)
    - [Connection Options](#connection-options)
    - [Read and Write Connections](#read-and-write-connections)
    - [Behind PgBouncer](#behind-pgbouncer)
- [Running SQL Queries](#running-sql-queries)
    - [Values and Names](#values-and-names)
    - [Reading Rows](#reading-rows)
    - [Running a General Statement](#running-a-general-statement)
    - [Using Multiple Connections](#using-multiple-connections)
- [Database Transactions](#database-transactions)
    - [Manually Using Transactions](#manually-using-transactions)
    - [Nested Transactions](#nested-transactions)
    - [Handling Deadlocks](#handling-deadlocks)
    - [After the Commit](#after-the-commit)
    - [Tasks and Transactions](#tasks-and-transactions)
- [Inspecting Your Databases](#inspecting-your-databases)
- [Listening for Query Events](#listening-for-query-events)
- [Errors](#errors)
- [Custom Drivers](#custom-drivers)
- [Testing](#testing)
    - [A Database of Its Own](#a-database-of-its-own)
    - [Counting Queries](#counting-queries)

## Introduction

Almost every application keeps its data in a database. Athenna talks to PostgreSQL with the
feature `postgres`, and runs your SQL with its values always apart from its text, so a value
never becomes SQL:

```toml
[dependencies]
athenna = { version = "0.1", features = ["postgres"] }
```

```rust no_run
use athenna::prelude::*;

# async fn example() -> Result<()> {
let users = Database::raw("SELECT * FROM users WHERE active = ?")
    .bind(true)
    .fetch_all()
    .await?;

for user in users {
    println!("{}", user.get::<String>("name")?);
}
# Ok(())
# }
```

For most queries, the [query builder](queries.md) writes the SQL for you, as
`Database::table("users").filter(col("active").eq(true)).find_many()`.

## Configuration

The connections live in the `database` section, `DatabaseConfig`, and `DB_CONNECTION`
chooses the default one, `postgres` when it is not set. Without a configuration, the
connection `postgres` reads these variables:

| Variable | What it is |
| --- | --- |
| `DB_URL` | The whole address, as `postgres://ana:secret@db.example.com:5432/orders`. It wins over the others |
| `DB_HOST`, `DB_PORT` | The server, `localhost` and `5432` when they are not set |
| `DB_USERNAME`, `DB_PASSWORD` | Who connects. The password is a `Secret`, never logged |
| `DB_DATABASE` | The name of the database |
| `DB_DEBUG` | `true` logs each query with its time. See [Listening for Query Events](#listening-for-query-events) |
| `DB_POOLER` | `true` when the server is behind PgBouncer. See [Behind PgBouncer](#behind-pgbouncer) |

`DB_MAX_LIMIT` is the most rows of a page of `paginate()` and `cursor_paginate()`, 10,000 when
it is not set, since the limit of a page often comes from a client.

Return the section from a `#[config]` function to create your own connections. Each one
starts with its driver, and its options come after it:

```rust standalone_crate
# use athenna::prelude::*;
#[config]
fn database() -> DatabaseConfig {
    DatabaseConfig {
        default: env("DB_CONNECTION", "postgres".to_string()),
        connections: DatabaseConfig::connections([
            ("postgres", ConnectionConfig::postgres().pool(1, 20)),
            ("reports", ConnectionConfig::postgres().url(env("REPORTS_DB_URL", String::new()))),
        ]),
        ..DatabaseConfig::default()
    }
}

assert_eq!(Config::get::<DatabaseConfig>().connections["postgres"].max_connections, Some(20));
```

### Connection Options

These are the options of a connection:

| Option | What it does |
| --- | --- |
| `.url(text)` | The whole address of the server |
| `.host(text)`, `.port(5432)`, `.credentials(user, password)`, `.database(name)` | The address in parts |
| `.pool(1, 10)` | The fewest and the most connections the pool keeps open |
| `.acquire_timeout(5.seconds())` | How long a query waits for a free connection of the pool. 30 seconds by default |
| `.statement_timeout(30.seconds())` | A query that runs longer fails with `E_QUERY_TIMEOUT` |
| `.ssl_mode(SslMode::Require)` | How the connection uses TLS. Without it, the `sslmode` of the URL, or `prefer` |
| `.slow_query(500.milliseconds())` | A query that takes longer is logged as a warning, with its place in your code |
| `.debug(true)` | Logs each query with its time, never its values |
| `.read([hosts])`, `.sticky(false)` | The replicas that answer the reads. See below |
| `.pooler(true)` | The server is behind a pooler in transaction mode |
| `.option(name, value)` | An option of a [custom driver](#custom-drivers) |

The pool opens its connections on the first query, so a program that never queries never
connects. In production, Athenna warns when a connection to another machine may go without
TLS, since anyone on the way could read the queries and the password: give it
`.ssl_mode(SslMode::Require)`, or `sslmode=require` in its URL.

### Read and Write Connections

You may send the reads to replicas of the database, so the primary only has the writes.
List the hosts of the replicas with `.read()`, with a port when it is not the one of the
primary. They use the user, the password and the database of the primary, which must be on
a host, not on a socket nor with `hostaddr`:

```rust
# use athenna::prelude::*;
let connection = ConnectionConfig::postgres().read(["replica-1.example.com", "10.0.0.7:5433"]);
# assert_eq!(connection.read.len(), 2);
```

A query that starts with `SELECT`, `VALUES` or `TABLE` goes to a replica chosen at random,
and everything else goes to the primary:

- writes, and a `WITH` that may hide one;
- a `SELECT` that locks, as `FOR UPDATE`, that writes, as `INTO`, or that calls `nextval()`,
  `setval()`, `set_config()` or an advisory lock;
- every query of a transaction;
- the functions that inspect the database, as `has_table()`;
- a query with `use_write_connection()`.

A replica gets a write a moment after the primary. So after a write or a transaction, the
reads of the same request, or command, stay on the primary, which already has it. A new
request starts on the replicas again. `.sticky(false)` turns that off, when your reads may
lag. A task of `tokio::spawn` starts without the writes of its request, so its reads go to
the replicas.

To read one query from the primary, as a row that another request has just written, you
may call `use_write_connection()`. The next reads go to the replicas as before:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let order = Database::raw("SELECT * FROM orders WHERE id = ?")
    .bind(7)
    .use_write_connection()
    .fetch_one()
    .await?;
# Ok(())
# }
```

A `SELECT` that calls a function of your own that writes fails on a replica, which only
reads: run it in a transaction, which goes to the primary and keeps the next reads there.

When a replica does not connect, its reads go to another replica, or to the primary when
there is none, and Athenna leaves it out for 30 seconds, with a warning in the log. The
first read waits `acquire_timeout` before it gives up on the replica.

### Behind PgBouncer

A pooler in transaction mode, as PgBouncer, gives each transaction any connection of
PostgreSQL. Set `DB_POOLER=true`, or `.pooler(true)`, so Athenna works within that:

- it never names a statement, since the next one may run on another connection;
- each query runs in a transaction of its own, which sets its `statement_timeout`;
- a statement that PostgreSQL refuses inside a transaction, as `CREATE DATABASE` or
  `VACUUM`, runs alone, and takes no values.

## Running SQL Queries

`Database::raw()` takes a text of SQL, and its methods run it on the default connection.

### Values and Names

Each `?` is a value of `bind()`, sent apart from the text. Any value that `serde` writes
works, and it takes the type of its column, so a text works for a `uuid`, a date or an enum,
and a struct for a `jsonb`. `??` is a name, as a column, checked and quoted:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
Database::raw("INSERT INTO users (name, meta) VALUES (?, ?)")
    .bind("Ana")
    .bind(json!({ "plan": "pro" }))
    .execute()
    .await?;

let names = Database::raw("SELECT ?? FROM users")
    .bind("name")
    .fetch_all()
    .await?;
# Ok(())
# }
```

A text with `$1`, `$2` is left as it is, which is how you write the `?` operators of `jsonb`:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let vips = Database::raw("SELECT * FROM users WHERE meta ? $1").bind("vip").fetch_all().await?;
# Ok(())
# }
```

The text of a query is a `&'static str`, so a value of a user never gets into it by
accident. To build a text while the program runs, as an `ORDER BY` from a list you trust,
wrap it in `RawSql::unchecked()`:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let column = "created_at";
let users = Database::raw(RawSql::unchecked(format!("SELECT * FROM users ORDER BY {column}")))
    .fetch_all()
    .await?;
# Ok(())
# }
```

### Reading Rows

A row is a `Record`: read a column with `get()`, or the whole row as JSON. These methods
read the result:

| Method | What it returns |
| --- | --- |
| `fetch_all()` | Every row, `Vec<Record>` |
| `fetch_one()` | The first row, or `E_NOT_FOUND_DATA_ERROR`, a 404 in a request |
| `fetch_optional()` | The first row, or `None` |
| `scalar::<T>()` | The first column of the first row |
| `fetch_all_as::<T>()`, `fetch_one_as::<T>()`, `fetch_optional_as::<T>()` | The rows as a type of `#[derive(Deserialize)]` |

```rust no_run
# use athenna::prelude::*;
use serde::Deserialize;

#[derive(Deserialize)]
struct User {
    id: i64,
    name: String,
}

# async fn example() -> Result<()> {
let total: i64 = Database::raw("SELECT count(*) FROM users").scalar().await?;
let user: User = Database::raw("SELECT id, name FROM users WHERE id = ?").bind(7).fetch_one_as().await?;
# Ok(())
# }
```

Values that JSON lacks keep their value: a `bytea` is base64 in JSON, and a `NaN` or an
infinity of a `float8` is the text `"NaN"` or `"Infinity"`.

### Running a General Statement

`execute()` runs a statement and returns how many rows it changed:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let deleted = Database::raw("DELETE FROM sessions WHERE expires_at < now()").execute().await?;
# Ok(())
# }
```

### Using Multiple Connections

`Database::connection()` gives a connection by its name, with the same methods. It fails
when the name is not in the configuration:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let orders = Database::connection("reports")?.raw("SELECT * FROM orders").fetch_all().await?;
# Ok(())
# }
```

## Database Transactions

`Database::transaction()` runs a function in a transaction. Every query inside it joins the
transaction, even in the functions it calls. When the function returns `Ok`, the transaction
commits; when it returns `Err`, it rolls back:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
Database::transaction(async || {
    Database::raw("UPDATE accounts SET balance = balance - 10 WHERE id = ?").bind(1).execute().await?;
    Database::raw("UPDATE accounts SET balance = balance + 10 WHERE id = ?").bind(2).execute().await?;

    Ok::<(), Exception>(())
})
.await?;
# Ok(())
# }
```

A failed statement fails the whole transaction, as in PostgreSQL. Even when your function
ignores its error and returns `Ok`, the transaction rolls back and returns an error with the
code `25P02`, so it never commits half of the work. To go on after a statement that may
fail, run it in a [nested transaction](#nested-transactions).

### Manually Using Transactions

`Database::start_transaction()` gives a transaction you commit or roll back yourself. Run its
queries with its own `raw()`, and change the schema with its `truncate()` and `drop_table()`,
which a rollback undoes too. When it is dropped without a commit, it rolls back:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let trx = Database::start_transaction().await?;

trx.raw("UPDATE stock SET quantity = quantity - 1 WHERE id = ?").bind(7).execute().await?;
trx.truncate("stock_reservations").await?;
trx.commit().await?;
# Ok(())
# }
```

### Nested Transactions

A transaction inside another one is a savepoint: when its function fails, only its own work
is undone, and the outer transaction goes on:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
Database::transaction(async || {
    Database::raw("INSERT INTO orders (item) VALUES (?)").bind("book").execute().await?;

    // A duplicated coupon only undoes the coupon.
    let coupon = Database::transaction(async || {
        Database::raw("INSERT INTO coupons (code) VALUES (?)").bind("WELCOME").execute().await
    })
    .await;

    Ok::<_, Exception>(coupon.is_ok())
})
.await?;
# Ok(())
# }
```

### Handling Deadlocks

Two transactions may wait for each other, or conflict as `Serializable`. `.attempts(3)` runs
the function again when PostgreSQL says so, up to three times. `.isolation()` and
`.read_only()` change the transaction:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
let total: i64 = Database::transaction(async || {
    Database::raw("SELECT sum(balance) FROM accounts").scalar::<i64>().await
})
.isolation(Isolation::Serializable)
.read_only()
.attempts(3)
.await?;
# Ok(())
# }
```

### After the Commit

`Database::after_commit()` runs a function after the commit of the transaction around it, or
at once when there is none. It never runs when the transaction rolls back, so an email is
never sent for an order that does not exist:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
Database::transaction(async || {
    Database::raw("INSERT INTO orders (item) VALUES (?)").bind("book").execute().await?;
    Database::after_commit(async || println!("The order exists now")).await;

    Ok::<(), Exception>(())
})
.await?;
# Ok(())
# }
```

### Tasks and Transactions

The transaction belongs to the task that runs it. A task of `tokio::spawn` inside it runs
its queries outside it, on another connection, and does not see what the transaction has not
committed yet. `Database::outside_transaction()` does the same for a function, as a log that
must stay even when the transaction rolls back:

```rust no_run
# use athenna::prelude::*;
# async fn example() -> Result<()> {
Database::outside_transaction(async || {
    Database::raw("INSERT INTO audit (action) VALUES (?)").bind("tried").execute().await
})
.await?;
# Ok(())
# }
```

## Inspecting Your Databases

These functions of `Database`, and of a connection, read and change the schema. They always
run on the primary:

| Function | What it does |
| --- | --- |
| `get_databases()`, `get_current_database()` | The names of the databases, and the one of the connection |
| `has_database(name)`, `create_database(name)`, `drop_database(name)` | A database of the server. `create_database` does nothing when it exists |
| `get_tables()`, `has_table(name)` | The tables of the database |
| `drop_table(name)`, `truncate(name)` | Remove a table, or every row of it |

## Listening for Query Events

`DB_DEBUG=true` logs each query with its SQL, its time and its place in your code. The
values are never logged, since they may be a password or an email. `.slow_query()` logs only
the queries that take longer, as warnings. The time includes the wait for a free connection
of the pool.

`Database::listen()` calls your function after each query of every connection, with its SQL,
its connection, its time, its place in your code and whether it failed:

```rust standalone_crate,no_run
# use athenna::prelude::*;
Database::listen(|query| {
    if query.time > 100.milliseconds() {
        Log::warn(format!("{} took {:?} at {:?}", query.sql, query.time, query.place));
    }
});
```

The place is the line of `Database::raw()` or `Database::table()`, and of the same methods of a
connection or of a transaction.

## Errors

Each error of the database becomes an exception with its code, so a request answers with the
right status. The SQL may be in an error; the values and the password never are:

| Code | Status | When |
| --- | --- | --- |
| `E_UNIQUE_VIOLATION` | 409 | A unique value exists already, with the table and the columns |
| `E_NOT_NULL_VIOLATION` | 422 | A column without a value |
| `E_FOREIGN_KEY_VIOLATION` | 409 | A key to a row that does not exist, or a row that others point to |
| `E_CHECK_VIOLATION` | 422 | A `CHECK` of the table refused the row |
| `E_NOT_FOUND_DATA_ERROR` | 404 | `fetch_one()` or `find_or_fail()` found nothing |
| `E_QUERY_TIMEOUT` | 500 | The query passed its [`.timeout()`](queries.md#limiting-the-time-of-a-query), or `statement_timeout` |
| `E_LOCK_TIMEOUT_ERROR` | 500 | A lock took too long |
| `E_NOT_CONNECTED_ERROR` | 500 | The server did not answer, or refused the user |
| `E_INVALID_VALUE` | 422 | A value of `bind()` does not fit its column |
| `E_DATABASE_INVALID_SQL` | 500 | A query that Athenna will not send, as a column that is not a name, or a cursor page without an order |
| `E_UNSUPPORTED_TYPE` | 500 | A column of a type that Athenna does not read: cast it, as `column::text` |
| `E_QUERY_ERROR` | 500 | Any other error of the database, with its code of PostgreSQL |

## Custom Drivers

You may write a driver of your own by implementing the `Driver` trait, and create it with
`DriverFactory::create_driver()`. Its function receives the name of the connection and its
configuration, with the options of `.option()`:

```rust standalone_crate
# use athenna::prelude::*;
use athenna::database::{Driver, DriverFactory, NoTransactions, Record, Statement};

struct Answers;

impl Driver for Answers {
    type Session = NoTransactions;

    async fn fetch(&self, _statement: Statement) -> Result<Vec<Record>, DatabaseError> {
        Ok(Vec::new())
    }

    async fn execute(&self, _statement: Statement) -> Result<u64, DatabaseError> {
        Ok(0)
    }
}

DriverFactory::create_driver("answers", |_connection, _config| Ok(Answers));
# assert!(DriverFactory::available_drivers().contains(&"answers".to_string()));
```

## Testing

With the feature `test`, each test of `#[athenna::test]` runs inside a transaction that
never commits, so the tests run in parallel on the database of `.env.test` and leave nothing
behind. Prepare that database once, with its tables, before the tests:

```rust standalone_crate,no_run
# use athenna::prelude::*;
#[athenna::test]
async fn creates_the_order() -> Result<()> {
    Database::raw("INSERT INTO orders (item) VALUES (?)").bind("book").execute().await?;

    let total: i64 = Database::raw("SELECT count(*) FROM orders").scalar().await?;

    assert_eq!(total, 1); // the orders of the other tests are not here
    Ok(())
}
```

Your code runs as in production: a transaction of your code is a savepoint inside the one of
the test, a failed statement fails it, and `after_commit()` runs at the end of your
transaction. A failed statement outside a transaction undoes only itself, so the test goes
on. A few things cannot run inside the transaction of a test:

- `Database::outside_transaction()` inside a transaction of your code fails at once;
- a task of `tokio::spawn` shares the connection of the test, so a task awaited inside a
  transaction of your code waits 10 seconds and fails;
- a command of `TestCommand::run()` runs in another process, which cannot see the transaction,
  so its queries fail;
- the isolation of a transaction does not change, since it is the one of the test.

### A Database of Its Own

For those tests, `database = copy` gives the test a copy of the database of `.env.test`, where
the commits are real. The copy is made from the database as a template, with
`CREATE DATABASE`, so nobody else may be connected to it at that moment: close the SQL editors
connected to it. The commands of `TestCommand::run()` use the copy too:

```rust standalone_crate,no_run
# use athenna::prelude::*;
#[athenna::test(database = copy)]
async fn the_command_sends_the_invoices() {
    let output = TestCommand::run("invoices:send").await;

    output.assert_succeeded();
}
```

Run these tests with `cargo nextest run`, which gives each one its own process.

### Counting Queries

`Database::assert_query_count()` checks how many queries ran since the start of the test, or
since the last call, so a test catches a query inside a loop:

```rust standalone_crate,no_run
# use athenna::prelude::*;
#[athenna::test]
async fn lists_the_orders() -> Result<()> {
    Database::raw("SELECT * FROM orders").fetch_all().await?;

    Database::assert_query_count(1);
    Ok(())
}
```
