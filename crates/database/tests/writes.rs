//! The writes of the query builder against PostgreSQL: `create`, `create_many`,
//! `create_or_*`, `upsert`, `update`, `delete`, `increment` and `decrement`.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used)]

mod common;

use athenna_database::prelude::*;
use common::{setup, table};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// A table of users with an email that is unique.
async fn users() -> String {
    setup();

    table(
        "id serial PRIMARY KEY, name text NOT NULL, email text UNIQUE, age int, \
         views int NOT NULL DEFAULT 0, created_at timestamptz NOT NULL DEFAULT now()",
    )
    .await
}

async fn count(table: &str) -> i64 {
    Database::raw(RawSql::unchecked(format!("SELECT count(*) FROM {table}")))
        .scalar()
        .await
        .unwrap()
}

/// The SQL of every statement from now on.
fn statements() -> std::sync::Arc<std::sync::Mutex<Vec<String>>> {
    let sql: std::sync::Arc<std::sync::Mutex<Vec<String>>> = std::sync::Arc::default();
    let kept = sql.clone();

    Database::listen(move |query: &athenna_database::QueryExecuted| {
        kept.lock().unwrap().push(query.sql.clone());
    });
    sql
}

/// Until a statement that starts as the pattern waits for the lock of another.
async fn wait_for_lock(pattern: &str) {
    for _ in 0..500 {
        let waits: i64 = Database::raw(
            "SELECT count(*) FROM pg_stat_activity WHERE wait_event_type = 'Lock' AND query LIKE ?",
        )
        .bind(pattern)
        .scalar()
        .await
        .unwrap();

        if waits > 0 {
            return;
        }

        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

async fn names(table: &str) -> Vec<String> {
    Database::table(table)
        .order_by("id")
        .pluck_many("name")
        .await
        .unwrap()
}

#[tokio::test]
async fn create_returns_the_row_with_its_id_and_defaults() {
    let table = users().await;

    let ana = Database::table(&table)
        .create(json!({ "name": "Ana", "email": "ana@example.com" }))
        .await
        .unwrap();
    let lima = Database::table(&table)
        .select(["id", "name"])
        .create(json!({ "name": "Lima" }))
        .await
        .unwrap();

    assert_eq!(ana.get::<i32>("id").unwrap(), 1);
    assert_eq!(ana.get::<i32>("views").unwrap(), 0);
    assert_eq!(ana.get::<Option<i32>>("age").unwrap(), None);
    assert!(ana.get::<String>("created_at").is_ok());
    assert_eq!(lima.columns().collect::<Vec<_>>(), ["id", "name"]);

    common::drop(&table).await;
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct Address {
    city: String,
}

#[derive(Serialize)]
struct Profile {
    name: String,
    nickname: Option<String>,
    avatar: Vec<u8>,
    tags: Vec<String>,
    labels: Vec<String>,
    address: Address,
}

#[tokio::test]
async fn create_writes_a_struct_into_the_types_of_its_columns() {
    setup();

    let table = table(
        "id serial PRIMARY KEY, name text NOT NULL, nickname text, avatar bytea NOT NULL, \
         tags text[] NOT NULL, labels jsonb NOT NULL, address jsonb NOT NULL",
    )
    .await;
    let profile = Profile {
        name: "Ana".into(),
        nickname: None,
        avatar: vec![0, 159, 255],
        tags: vec!["admin".into(), "staff".into()],
        labels: vec!["blue".into()],
        address: Address {
            city: "Lima".into(),
        },
    };

    Database::table(&table).create(&profile).await.unwrap();

    let read = Database::table(&table).find_or_fail().await.unwrap();

    assert_eq!(read.get::<String>("name").unwrap(), "Ana");
    assert_eq!(read.get::<Option<String>>("nickname").unwrap(), None);
    // A `bytea` reads as base64.
    assert_eq!(read.get::<String>("avatar").unwrap(), "AJ//");
    assert_eq!(read.get::<Vec<String>>("tags").unwrap(), profile.tags);
    assert_eq!(read.get::<Vec<String>>("labels").unwrap(), profile.labels);
    assert_eq!(read.get::<Address>("address").unwrap(), profile.address);

    common::drop(&table).await;
}

#[tokio::test]
async fn create_and_create_many_refuse_the_data_of_the_other() {
    let table = users().await;

    let list = Database::table(&table)
        .create(json!([{ "name": "Ana" }]))
        .await
        .unwrap_err();
    let one = Database::table(&table)
        .create_many(json!({ "name": "Ana" }))
        .await
        .unwrap_err();

    assert!(matches!(list, DatabaseError::WrongMethod { .. }));
    assert!(matches!(one, DatabaseError::WrongMethod { .. }));
    assert_eq!(
        athenna_common::Exception::from(list).code,
        "E_WRONG_METHOD_ERROR"
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn create_many_returns_the_rows_and_a_missing_column_takes_its_default() {
    let table = users().await;

    let created = Database::table(&table)
        .create_many(json!([
            { "name": "Ana", "views": 5 },
            { "name": "Lima" },
        ]))
        .set("age", raw("? + 1").bind(29))
        .await
        .unwrap();
    let none = Database::table(&table)
        .create_many(Vec::<Address>::new())
        .await
        .unwrap();

    assert_eq!(created.len(), 2);
    assert_eq!(created[0].get::<i32>("views").unwrap(), 5);
    assert_eq!(created[1].get::<i32>("views").unwrap(), 0);
    assert_eq!(created[1].get::<i32>("age").unwrap(), 30);
    assert!(none.is_empty());

    common::drop(&table).await;
}

/// 1,500 rows, the 1,200th without a name: the second `INSERT` fails.
fn rows_failing_in_the_second_batch() -> Vec<serde_json::Value> {
    (1..=1_500)
        .map(|index| match index {
            1_200 => json!({ "name": null }),
            index => json!({ "name": format!("user {index}") }),
        })
        .collect()
}

#[tokio::test]
async fn create_many_writes_every_batch_or_none_outside_a_transaction() {
    let table = users().await;

    let error = Database::table(&table)
        .create_many(rows_failing_in_the_second_batch())
        .await
        .unwrap_err();
    let created = Database::table(&table)
        .create_many(vec![json!({ "name": "Ana" }); 1_500])
        .await
        .unwrap();

    assert!(matches!(error, DatabaseError::NotNullViolation { .. }));
    assert_eq!(created.len(), 1_500);
    assert_eq!(count(&table).await, 1_500);

    common::drop(&table).await;
}

#[tokio::test]
async fn create_many_writes_every_batch_or_none_inside_a_transaction() {
    let table = users().await;

    let failed = Database::transaction(async || {
        Database::table(&table)
            .create_many(rows_failing_in_the_second_batch())
            .await
    })
    .await;

    assert!(failed.is_err());
    assert_eq!(count(&table).await, 0);

    let trx = Database::start_transaction().await.unwrap();
    let failed = trx
        .table(&table)
        .create_many(rows_failing_in_the_second_batch())
        .await;

    assert!(failed.is_err());

    // The batches ran in a savepoint, undone: the transaction goes on.
    trx.commit().await.unwrap();

    assert_eq!(count(&table).await, 0);

    common::drop(&table).await;
}

#[tokio::test]
async fn create_many_in_a_transaction_keeps_no_batch_when_a_value_is_refused_before_postgres() {
    let table = users().await;
    // Too big for an `int`: refused before PostgreSQL runs the second `INSERT`, so nothing
    // ends the transaction.
    let rows: Vec<serde_json::Value> = (1..=1_500)
        .map(|index| match index {
            1_200 => json!({ "name": "Lima", "age": 3_000_000_000_i64 }),
            index => json!({ "name": format!("user {index}") }),
        })
        .collect();

    let trx = Database::start_transaction().await.unwrap();
    let error = trx.table(&table).create_many(rows).await.unwrap_err();

    assert!(
        matches!(error, DatabaseError::InvalidValue { .. }),
        "{error:?}"
    );

    // The transaction goes on, without the first batch.
    trx.table(&table)
        .create(json!({ "name": "Ana" }))
        .await
        .unwrap();
    trx.commit().await.unwrap();

    assert_eq!(names(&table).await, ["Ana"]);

    common::drop(&table).await;
}

#[tokio::test]
async fn create_writes_a_float_that_is_not_a_number() {
    setup();

    #[derive(Serialize)]
    struct Reading {
        score: f64,
    }

    let table = table("score float8").await;

    Database::table(&table)
        .create(Reading { score: f64::NAN })
        .await
        .unwrap();

    let score: String = Database::raw(RawSql::unchecked(format!(
        "SELECT score::text FROM {table}"
    )))
    .scalar()
    .await
    .unwrap();

    assert_eq!(score, "NaN");

    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_update_changes_one_row_of_a_partitioned_table() {
    setup();

    let table = table("id int NOT NULL, name text NOT NULL, age int").await;
    let partitioned = format!("{table}_parts");

    // Each partition is a table of its own, where the first row has the same `ctid`.
    for sql in [
        format!("CREATE TABLE {partitioned} (LIKE {table}) PARTITION BY RANGE (id)"),
        format!(
            "CREATE TABLE {partitioned}_1 PARTITION OF {partitioned} FOR VALUES FROM (0) TO (10)"
        ),
        format!(
            "CREATE TABLE {partitioned}_2 PARTITION OF {partitioned} FOR VALUES FROM (10) TO (20)"
        ),
        format!("INSERT INTO {partitioned} VALUES (1, 'Ana', 30), (11, 'Lima', 40)"),
    ] {
        Database::raw(RawSql::unchecked(sql))
            .execute()
            .await
            .unwrap();
    }

    let row = Database::table(&partitioned)
        .filter(col("name").eq("Ana"))
        .create_or_update(json!({ "age": 31 }))
        .await
        .unwrap();

    assert_eq!(row.get::<i32>("age").unwrap(), 31);

    let ages: Vec<Option<i32>> = Database::table(&partitioned)
        .order_by("id")
        .pluck_many("age")
        .await
        .unwrap();

    assert_eq!(ages, [Some(31), Some(40)]);

    common::drop(&partitioned).await;
    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_update_at_the_same_time_changes_the_row_without_inserting_another() {
    setup();

    // No unique index: only the update keeps the row alone.
    let table = table("id serial PRIMARY KEY, name text NOT NULL, age int").await;

    Database::table(&table)
        .create(json!({ "name": "Ana", "age": 0 }))
        .await
        .unwrap();

    let tasks: Vec<_> = (1..=50)
        .map(|age| {
            let table = table.clone();

            tokio::spawn(async move {
                Database::table(&table)
                    .filter(col("name").eq("Ana"))
                    .create_or_update(json!({ "age": age }))
                    .await
            })
        })
        .collect();

    for task in tasks {
        task.await.unwrap().unwrap();
    }

    let age: i32 = Database::table(&table).pluck("age").await.unwrap().unwrap();

    assert_eq!(count(&table).await, 1);
    assert!((1..=50).contains(&age));

    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_update_locks_a_row_that_another_request_changed_while_it_waited() {
    setup();

    let table = table("id serial PRIMARY KEY, name text NOT NULL, age int").await;

    Database::table(&table)
        .create(json!({ "name": "Ana", "age": 0 }))
        .await
        .unwrap();

    // The other request changes the row and keeps its lock until the commit.
    let other = Database::start_transaction().await.unwrap();

    other
        .table(&table)
        .filter(col("name").eq("Ana"))
        .update(json!({ "age": 1 }))
        .await
        .unwrap();

    let sql = statements();
    let waiting = {
        let table = table.clone();

        tokio::spawn(async move {
            Database::table(&table)
                .filter(col("name").eq("Ana"))
                .create_or_update(json!({ "age": 2 }))
                .await
        })
    };

    wait_for_lock(&format!("UPDATE \"{table}\"%")).await;
    other.commit().await.unwrap();

    let record = waiting.await.unwrap().unwrap();
    let locked = sql
        .lock()
        .unwrap()
        .iter()
        .any(|sql| sql.starts_with("SELECT tableoid") && sql.ends_with("FOR UPDATE"));

    assert_eq!(record.get::<i32>("age").unwrap(), 2);
    assert!(locked);
    assert_eq!(count(&table).await, 1);

    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_update_changes_the_row_that_another_request_inserted_first() {
    let table = users().await;
    let other = Database::start_transaction().await.unwrap();

    other
        .table(&table)
        .create(json!({ "name": "Ana", "email": "ana@example.com" }))
        .await
        .unwrap();

    let waiting = {
        let table = table.clone();

        tokio::spawn(async move {
            Database::table(&table)
                .filter(col("email").eq("ana@example.com"))
                .create_or_update(json!({ "name": "Lima", "email": "ana@example.com" }))
                .await
        })
    };

    // Its insert waits for the unique index, until the other one commits.
    wait_for_lock(&format!("INSERT INTO \"{table}\"%")).await;
    other.commit().await.unwrap();

    let record = waiting.await.unwrap().unwrap();

    assert_eq!(record.get::<String>("name").unwrap(), "Lima");
    assert_eq!(names(&table).await, ["Lima"]);

    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_update_returns_the_error_of_the_query_before_writing() {
    let table = users().await;

    Database::table(&table)
        .create(json!({ "name": "Ana", "age": 30 }))
        .await
        .unwrap();

    // `nulls_last()` without an order is a mistake of the query.
    let error = Database::table(&table)
        .filter(col("name").eq("Ana"))
        .nulls_last()
        .create_or_update(json!({ "age": 31 }))
        .await;

    assert!(error.is_err());
    assert_eq!(
        Database::table(&table).pluck::<i32>("age").await.unwrap(),
        Some(30)
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn update_of_a_table_with_an_alias_returns_the_rows_in_order() {
    let table = users().await;

    Database::table(&table)
        .create_many(json!([
            { "name": "Ana", "age": 30 },
            { "name": "Lima", "age": 40 },
            { "name": "Rui", "age": 20 },
        ]))
        .await
        .unwrap();

    let rows = Database::table(format!("{table} AS u"))
        .select(["u.name", "u.age"])
        .filter(col("u.age").ge(25))
        .order_by_desc("u.age")
        .update(json!({ "views": 1 }))
        .await
        .unwrap();
    let names: Vec<String> = rows
        .iter()
        .map(|row| row.get::<String>("name").unwrap())
        .collect();

    assert_eq!(names, ["Lima", "Ana"]);
    assert!(rows[0].get::<i32>("views").is_err());

    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_update_changes_only_the_first_row_that_matches() {
    let table = users().await;

    Database::table(&table)
        .create_many(json!([
            { "name": "Ana", "age": 30 },
            { "name": "Ana", "age": 31 },
        ]))
        .await
        .unwrap();

    let changed = Database::table(&table)
        .filter(col("name").eq("Ana"))
        .order_by("id")
        .create_or_update(json!({ "name": "Ana", "age": 40 }))
        .await
        .unwrap();
    let created = Database::table(&table)
        .filter(col("name").eq("Lima"))
        .create_or_update(json!({ "name": "Lima", "age": 50 }))
        .await
        .unwrap();
    let ages: Vec<i32> = Database::table(&table)
        .order_by("id")
        .pluck_many("age")
        .await
        .unwrap();

    assert_eq!(changed.get::<i32>("id").unwrap(), 1);
    assert_eq!(created.get::<String>("name").unwrap(), "Lima");
    assert_eq!(ages, [40, 31, 50]);

    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_update_changes_the_row_found_or_fails_on_another_unique_index() {
    let table = users().await;

    Database::table(&table)
        .create(json!({ "name": "Ana", "email": "ana@example.com" }))
        .await
        .unwrap();

    // The filter misses the row, as a request that looked before another inserted it.
    let error = Database::transaction(async || {
        Database::table(&table)
            .filter(col("name").eq("Nobody"))
            .create_or_update(json!({ "name": "Ana Lima", "email": "ana@example.com" }))
            .await
    })
    .await
    .unwrap_err();

    assert!(matches!(error, DatabaseError::UniqueViolation { .. }));

    let trx = Database::start_transaction().await.unwrap();
    let changed = trx
        .table(&table)
        .filter(col("email").eq("ana@example.com"))
        .create_or_update(json!({ "name": "Ana Lima", "email": "ana@example.com" }))
        .await
        .unwrap();

    trx.commit().await.unwrap();

    assert_eq!(changed.get::<String>("name").unwrap(), "Ana Lima");
    assert_eq!(names(&table).await, ["Ana Lima"]);

    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_ignore_skips_a_row_that_exists_or_hits_a_unique_index() {
    let table = users().await;

    let created = Database::table(&table)
        .filter(col("email").eq("ana@example.com"))
        .create_or_ignore(json!({ "name": "Ana", "email": "ana@example.com" }))
        .await
        .unwrap();
    let found = Database::table(&table)
        .filter(col("email").eq("ana@example.com"))
        .create_or_ignore(json!({ "name": "Other", "email": "ana@example.com" }))
        .await
        .unwrap();

    // Inside a transaction, the skipped insert does not end it.
    Database::transaction(async || {
        let skipped = Database::table(&table)
            .filter(col("name").eq("Nobody"))
            .create_or_ignore(json!({ "name": "Other", "email": "ana@example.com" }))
            .await?;

        assert!(skipped.is_none());

        Database::table(&table)
            .create(json!({ "name": "Lima" }))
            .await
            .map(drop)
    })
    .await
    .unwrap();

    assert!(created.is_some());
    assert!(found.is_none());
    assert_eq!(names(&table).await, ["Ana", "Lima"]);

    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_first_returns_the_row_found_or_created() {
    let table = users().await;

    let trx = Database::start_transaction().await.unwrap();
    let created = trx
        .table(&table)
        .filter(col("email").eq("ana@example.com"))
        .create_or_first(json!({ "name": "Ana", "email": "ana@example.com" }))
        .await
        .unwrap();
    let found = trx
        .table(&table)
        .filter(col("email").eq("ana@example.com"))
        .create_or_first(json!({ "name": "Other", "email": "ana@example.com" }))
        .await
        .unwrap();

    trx.commit().await.unwrap();

    let conflict = Database::table(&table)
        .filter(col("name").eq("Nobody"))
        .create_or_first(json!({ "name": "Other", "email": "ana@example.com" }))
        .await
        .unwrap_err();

    assert_eq!(
        created.get::<i32>("id").unwrap(),
        found.get::<i32>("id").unwrap()
    );
    assert_eq!(found.get::<String>("name").unwrap(), "Ana");
    assert!(matches!(conflict, DatabaseError::UniqueViolation { .. }));

    common::drop(&table).await;
}

#[tokio::test]
async fn upsert_inserts_new_rows_and_changes_the_others() {
    setup();

    let table = table(
        "departure text NOT NULL, destination text NOT NULL, price int NOT NULL, \
         UNIQUE (departure, destination)",
    )
    .await;
    let prices = async || -> Vec<i32> {
        Database::table(&table)
            .order_by("departure")
            .pluck_many("price")
            .await
            .unwrap()
    };

    let inserted = Database::table(&table)
        .upsert(
            json!([
                { "departure": "Lima", "destination": "Quito", "price": 99 },
                { "departure": "Quito", "destination": "Lima", "price": 150 },
            ]),
            ["departure", "destination"],
            ["price"],
        )
        .await
        .unwrap();
    let changed = Database::table(&table)
        .upsert(
            json!({ "departure": "Lima", "destination": "Quito", "price": 80 }),
            ["departure", "destination"],
            ["price"],
        )
        .await
        .unwrap();
    let kept = Database::table(&table)
        .upsert(
            json!({ "departure": "Quito", "destination": "Lima", "price": 1 }),
            ["departure", "destination"],
            Vec::<String>::new(),
        )
        .await
        .unwrap();

    assert_eq!((inserted, changed, kept), (2, 1, 0));
    assert_eq!(prices().await, [80, 150]);

    common::drop(&table).await;
}

#[tokio::test]
async fn update_returns_the_rows_after_the_change() {
    let table = users().await;

    Database::table(&table)
        .create_many(json!([
            { "name": "Ana", "age": 30 },
            { "name": "Bia", "age": 17 },
            { "name": "Lima", "age": 45 },
        ]))
        .await
        .unwrap();

    // The rows come back even when the change makes them stop matching.
    let renamed = Database::table(&table)
        .filter(col("name").eq("Ana"))
        .update(json!({ "name": "Ana Lima" }))
        .await
        .unwrap();
    let ordered = Database::table(&table)
        .select(["id"])
        .filter(col("age").ge(18))
        .order_by_desc("id")
        .update(json!({ "views": 1 }))
        .set("age", raw("age + ?").bind(1))
        .await
        .unwrap();
    let none = Database::table(&table)
        .filter(col("name").eq("Nobody"))
        .update(json!({ "name": "Other" }))
        .await
        .unwrap();

    assert_eq!(renamed.len(), 1);
    assert_eq!(renamed[0].get::<String>("name").unwrap(), "Ana Lima");
    assert_eq!(
        ordered
            .iter()
            .map(|row| row.get::<i32>("id").unwrap())
            .collect::<Vec<_>>(),
        [3, 1]
    );
    assert_eq!(ordered[0].columns().collect::<Vec<_>>(), ["id"]);
    assert!(none.is_empty());

    let ages: Vec<i32> = Database::table(&table)
        .order_by("id")
        .pluck_many("age")
        .await
        .unwrap();

    assert_eq!(ages, [31, 17, 46]);

    common::drop(&table).await;
}

#[tokio::test]
async fn update_with_a_limit_is_refused_before_the_database() {
    let table = users().await;

    let error = Database::table(&table)
        .limit(1)
        .update(json!({ "name": "Other" }))
        .await
        .unwrap_err();

    assert!(matches!(error, DatabaseError::InvalidSql { .. }));

    common::drop(&table).await;
}

#[tokio::test]
async fn delete_removes_the_rows_that_match_and_counts_them() {
    let table = users().await;

    Database::table(&table)
        .create_many(json!([{ "name": "Ana" }, { "name": "Bia" }, { "name": "Lima" }]))
        .await
        .unwrap();

    let removed = Database::table(&table)
        .filter(col("name").is_in(["Ana", "Bia"]))
        .delete()
        .await
        .unwrap();
    let none = Database::table(&table)
        .filter(col("name").eq("Nobody"))
        .delete()
        .await
        .unwrap();

    assert_eq!((removed, none), (2, 0));
    assert_eq!(names(&table).await, ["Lima"]);

    common::drop(&table).await;
}

#[tokio::test]
async fn increment_and_decrement_change_a_column_in_the_database() {
    let table = users().await;

    Database::table(&table)
        .create_many(json!([{ "name": "Ana" }, { "name": "Lima" }]))
        .await
        .unwrap();

    let ana = || Database::table(&table).filter(col("name").eq("Ana"));

    let changed = ana().increment("views", 5).await.unwrap();

    ana().decrement("views", 2).await.unwrap();
    Database::table(&table).increment("views", 1).await.unwrap();

    let views: Vec<i32> = Database::table(&table)
        .order_by("id")
        .pluck_many("views")
        .await
        .unwrap();

    assert_eq!(changed, 1);
    assert_eq!(views, [4, 1]);

    common::drop(&table).await;
}

#[tokio::test]
async fn concurrent_increments_all_count() {
    let table = users().await;

    Database::table(&table)
        .create(json!({ "name": "Ana" }))
        .await
        .unwrap();

    let increments = (0..20).map(|_| {
        let table = table.clone();

        tokio::spawn(async move { Database::table(&table).increment("views", 1).await })
    });

    for increment in increments {
        increment.await.unwrap().unwrap();
    }

    let views: Option<i32> = Database::table(&table).pluck("views").await.unwrap();

    assert_eq!(views, Some(20));

    common::drop(&table).await;
}
