# Database

## One query for each item of a list (N+1)

- **The sign:** a query inside a loop. 50 orders make 51 queries.
- **Do:** read everything with a `JOIN`, or with a second query that takes all the ids: `WHERE order_id = ANY(?)`.
- **Prove it:** `Database::assert_query_count()` in the test.

## A query is slow

1. Run it with `EXPLAIN (ANALYZE, BUFFERS)`, with as much data as production.
2. Create an index on what the `WHERE` and the `ORDER BY` use, in that order of columns.
3. Create one for each foreign key. PostgreSQL does not, and then deleting one parent reads the whole table.
4. Select only the columns that you need, above all when one is a large JSON.

**Not when:** the table is small, or it receives many writes and few reads. Each index makes a write slower.

## A list is large

- **Do:** always have a limit, and say if there is more.
- **The page 5,000 is slow:** `OFFSET` reads everything before it. Use a cursor: `WHERE (created_at, id) < (?, ?) ORDER BY created_at DESC, id DESC LIMIT 20`.
- **The total is slow:** do not show it, or show "more than 1,000".

## The connections run out

- **Do:** have one pool for the program, and never one for each request. The servers together must ask for less than the maximum of the database.
- **Do:** never call another service inside a transaction: it holds a connection all that time.
- **Many servers, or serverless:** put PgBouncer in the middle.

## An `UPDATE` changes too much

- **Do:** refuse a filter that is empty. An optional filter that disappears changes every row.
- **Do:** check how many rows it changed.

## Reads are too many for one server

- **Do:** first an index, then a cache, and only then a replica. A replica is late: read from the main one right after a write.

## Read more

- `athenna guide database/database#connection-options`
- `athenna guide database/database#read-and-write-connections`
- `athenna guide database/database#behind-pgbouncer`
- `athenna guide database/database#counting-queries`
- `athenna guide common/pagination#paginating-with-a-cursor`
