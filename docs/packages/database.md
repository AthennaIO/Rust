# database

> Models, relations, queries, transactions, migrations, seeders and factories.

- Crate: `athenna-database`
- Candidates in Rust: sqlx
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md), [logger](logger.md), [artisan](artisan.md)

## Decisions

- The queries have `where_eq`, `where_op` and `where_group` for the forms of `where`.
- PostgreSQL first. No other driver is planned now.
- `#[model]` creates the columns, the relations and the conversion of rows.
- Relations that were not loaded return an error that says so. They are never loaded in silence.
- It is the largest package, so it has its own plan, split in parts.

## Security

- Column names that come from a request, such as `order_by` and JSON paths, are checked against the model.
- Raw SQL accepts values only as bindings.

## Performance and memory

- The faker exists only in test builds.
- `save` compares only the changed columns, without a copy of the whole row.
- Count and page of `paginate`, and relations at the same level, run together outside a transaction.

## To decide in the plan

- A list of models is a `Vec`.
- `FilterOptions`, `Filters` and `PaginatedResponse` already exist in `common`. `.paginate()` returns a `PaginatedResponse`, whose pages start at 0.

- The crate for dates. `common` already adds `1.hours()` and `2.days()` to numbers, and they return a `Duration`. `jiff` and `time` have methods with the same names, so they cannot be imported together.
- `with("a.b", closure)` must not ignore the closure. Write the right behavior in the plan.
- The check of unique values before writing can fail between two requests. Trust the constraint of the database instead?
- Decide the right behavior of `where_has` and of a custom select before writing their tests.
- From `crypt` (decided on 2026-12-24): a column `Encrypted<T>`, as Laravel has, and `PasswordHash` as a column.
- From the plan of `test`, on 2026-12-24: hooks that prepare and clean the data of a whole file of tests, and a clean database for each test. Each test of nextest has its own process, so the plan decides how the tests share or create a database.
- From `validator` (approved on 2026-12-26): the rules `unique` and `exists`, async, behind a feature, with the options `table`, `column`, `max` and `min`, and their 12 tests. The crate for dates, chosen here, also brings the rules of dates to the validator, as `after` and `before`. How a rule receives data of the request, as the id of the user, is decided with `unique`, whose usual case is "unique, except the user itself".
- From `view` (approved on 2026-12-26): the type of a date also gives `.format()` to the templates, as `appointment.start_date.format('DD/MM/YYYY')`, with tokens as `DD/MM/YYYY`.
