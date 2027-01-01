//! The database of a test of `#[athenna::test]` on PostgreSQL: one transaction for the whole
//! test process, never committed, or a copy of its own with `database = copy`. Each test of
//! nextest has a process of its own, so each one may turn the harness on.

#![cfg(all(feature = "postgres", feature = "testing"))]
#![allow(clippy::unwrap_used)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use athenna_common::Exception;
use athenna_config::{Config, Env};
use athenna_database::Raw;
use athenna_database::prelude::*;
use common::{URL, unique};

/// As `#[athenna::test]` does: the harness of this process, with the database of the tests.
fn harness() {
    athenna_common::__private::harness::enter();
    Env::set("APP_ENV", "test");
    Env::set("ATHENNA_TEST_DATABASE", "transaction");
    Env::set("DB_URL", URL);
}

async fn count(table: &str) -> i64 {
    Database::raw(RawSql::unchecked(format!("SELECT count(*) FROM {table}")))
        .scalar()
        .await
        .unwrap()
}

async fn table() -> String {
    let name = unique();

    Database::raw(RawSql::unchecked(format!(
        "CREATE TABLE {name} (id serial PRIMARY KEY, email text UNIQUE)"
    )))
    .execute()
    .await
    .unwrap();
    name
}

fn insert(table: &str, email: &str) -> Raw {
    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (email) VALUES (?)"
    )))
    .bind(email.to_string())
}

#[tokio::test]
async fn a_failure_outside_a_transaction_undoes_only_its_statement() {
    harness();

    let table = table().await;

    insert(&table, "ana@example.com").execute().await.unwrap();

    let repeated = insert(&table, "ana@example.com")
        .execute()
        .await
        .unwrap_err();

    insert(&table, "lima@example.com").execute().await.unwrap();

    assert_eq!(Exception::from(repeated).status, 409);
    assert_eq!(count(&table).await, 2);
}

#[tokio::test]
async fn nothing_of_the_test_reaches_another_connection() {
    harness();
    Config::set(
        "database.connections.other",
        ConnectionConfig::postgres().url(URL.into()),
    )
    .unwrap();

    let table = table().await;

    // Each connection has a transaction of its own, so the other one never sees the table.
    assert!(Database::has_table(&table).await.unwrap());
    assert!(
        !Database::connection("other")
            .unwrap()
            .has_table(&table)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_failure_ignored_inside_a_transaction_fails_it_as_in_production() {
    harness();

    let table = table().await;
    let error = Database::transaction(async || {
        insert(&table, "ana@example.com").execute().await?;

        let _ = insert(&table, "ana@example.com").execute().await;

        insert(&table, "lima@example.com").execute().await
    })
    .await
    .unwrap_err();

    assert!(matches!(&error, DatabaseError::Query { code: Some(code), .. } if code == "25P02"));

    // The transaction of the test goes on.
    insert(&table, "bia@example.com").execute().await.unwrap();
    assert_eq!(count(&table).await, 1);
}

#[tokio::test]
async fn after_commit_runs_at_the_end_of_the_transaction_of_the_application() {
    harness();

    let table = table().await;
    let ran = Arc::new(AtomicU32::new(0));
    let during = ran.clone();

    Database::transaction(async || {
        insert(&table, "ana@example.com").execute().await?;

        let ran = during.clone();

        Database::after_commit(async move || {
            ran.fetch_add(1, Ordering::SeqCst);
        })
        .await;

        assert_eq!(during.load(Ordering::SeqCst), 0);
        Ok::<(), DatabaseError>(())
    })
    .await
    .unwrap();

    assert_eq!(ran.load(Ordering::SeqCst), 1);

    let now = ran.clone();

    Database::after_commit(async move || {
        now.fetch_add(1, Ordering::SeqCst);
    })
    .await;

    assert_eq!(ran.load(Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_spawned_task_sees_the_transaction_of_the_test() {
    harness();

    let table = table().await;
    let spawned = table.clone();

    tokio::spawn(async move { insert(&spawned, "ana@example.com").execute().await })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(count(&table).await, 1);
}

#[tokio::test]
async fn outside_transaction_inside_a_transaction_fails_at_once() {
    harness();

    let table = table().await;
    let error = Database::transaction(async || {
        insert(&table, "ana@example.com").execute().await?;

        Database::outside_transaction(async || insert(&table, "lima@example.com").execute().await)
            .await
    })
    .await
    .unwrap_err();

    assert!(error.to_string().contains("database = copy"), "{error}");
}

#[tokio::test]
async fn start_transaction_is_a_savepoint_of_the_test() {
    harness();

    let table = table().await;
    let trx = Database::start_transaction().await.unwrap();

    trx.raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (email) VALUES ('ana@example.com')"
    )))
    .execute()
    .await
    .unwrap();
    trx.commit().await.unwrap();

    let trx = Database::start_transaction().await.unwrap();

    trx.raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (email) VALUES ('lima@example.com')"
    )))
    .execute()
    .await
    .unwrap();
    trx.rollback().await.unwrap();

    let trx = Database::start_transaction().await.unwrap();

    trx.raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (email) VALUES ('bia@example.com')"
    )))
    .execute()
    .await
    .unwrap();
    drop(trx);

    assert_eq!(count(&table).await, 1);
}

#[tokio::test]
async fn a_transaction_that_only_reads_gives_the_writes_back_after_it() {
    harness();

    let table = table().await;
    let refused = Database::transaction(async || insert(&table, "ana@example.com").execute().await)
        .read_only()
        .await
        .unwrap_err();

    assert!(matches!(&refused, DatabaseError::Query { code: Some(code), .. } if code == "25006"));

    let read: i64 = Database::transaction(async || {
        Database::raw(RawSql::unchecked(format!("SELECT count(*) FROM {table}")))
            .scalar()
            .await
    })
    .read_only()
    .await
    .unwrap();

    insert(&table, "lima@example.com").execute().await.unwrap();

    assert_eq!(read, 0);
    assert_eq!(count(&table).await, 1);
}

#[tokio::test]
async fn attempts_run_the_function_again_inside_the_test() {
    harness();

    let table = table().await;
    let tries = AtomicU32::new(0);

    Database::transaction(async || {
        insert(&table, "ana@example.com").execute().await?;

        if tries.fetch_add(1, Ordering::SeqCst) == 0 {
            Database::raw("DO $$ BEGIN RAISE EXCEPTION 'conflict' USING ERRCODE = '40001'; END $$")
                .execute()
                .await?;
        }

        Ok::<(), DatabaseError>(())
    })
    .attempts(2)
    .await
    .unwrap();

    assert_eq!(tries.load(Ordering::SeqCst), 2);
    assert_eq!(count(&table).await, 1);
}

#[tokio::test]
async fn a_statement_cancelled_in_the_middle_is_undone() {
    harness();

    let table = table().await;
    let sql = RawSql::unchecked(format!(
        "INSERT INTO {table} (email) SELECT 'ana@example.com' FROM pg_sleep(1)"
    ));
    let cancelled =
        tokio::time::timeout(Duration::from_millis(200), Database::raw(sql).execute()).await;

    assert!(cancelled.is_err());

    insert(&table, "lima@example.com").execute().await.unwrap();
    assert_eq!(count(&table).await, 1);
}

#[tokio::test]
async fn close_all_rolls_the_test_back_without_waiting() {
    harness();

    let table = table().await;

    tokio::time::timeout(Duration::from_secs(5), Database::close_all())
        .await
        .unwrap()
        .unwrap();

    // A new transaction, where the table never was.
    assert!(!Database::has_table(&table).await.unwrap());
}

#[test]
fn the_transaction_of_the_test_stays_in_its_runtime() {
    harness();

    let runtime = || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    };

    runtime().block_on(async { Database::raw("SELECT 1").execute().await.unwrap() });

    let error = runtime()
        .block_on(async { Database::raw("SELECT 1").execute().await })
        .unwrap_err();

    assert!(error.to_string().contains("another runtime"), "{error}");
}

#[tokio::test]
async fn a_process_that_is_not_the_test_refuses_to_query() {
    // As a command that a test starts: the variables reach it, the harness does not.
    Env::set("APP_ENV", "test");
    Env::set("ATHENNA_TEST_DATABASE", "transaction");
    Env::set("DB_URL", URL);

    let error = Database::raw("SELECT 1").execute().await.unwrap_err();

    assert_eq!(Exception::from(error.clone()).code, "E_NOT_CONNECTED_ERROR");
    assert!(error.to_string().contains("database = copy"), "{error}");
}

#[tokio::test]
async fn a_copy_is_a_database_of_its_own_with_real_commits() {
    // The source: a database that no other test uses.
    Env::set("DB_URL", URL);

    let source = unique();

    Database::create_database(&source).await.unwrap();

    let source_url = format!("{}/{source}", URL.trim_end_matches("/athenna"));

    Env::set("DB_URL", &source_url);
    Database::raw("CREATE TABLE users (email text)")
        .execute()
        .await
        .unwrap();
    Database::raw("INSERT INTO users VALUES ('ana@example.com')")
        .execute()
        .await
        .unwrap();
    Database::close_all().await.unwrap();

    // The test: its copy, in a slot of its own.
    athenna_common::__private::harness::enter();
    Env::set("APP_ENV", "test");
    athenna_database::__private::copy_databases().await.unwrap();

    let copy: String = Database::raw("SELECT current_database()")
        .scalar()
        .await
        .unwrap();

    assert!(copy.starts_with(&format!("{source}_test_")), "{copy}");
    assert_eq!(count("users").await, 1);

    Database::raw("INSERT INTO users VALUES ('lima@example.com')")
        .execute()
        .await
        .unwrap();
    Database::close_all().await.unwrap();

    // Committed in the copy, and nothing in the source.
    assert_eq!(count("users").await, 2);

    Database::close_all().await.unwrap();
    Env::set("APP_ENV", "production");
    assert_eq!(count("users").await, 1);

    Database::close_all().await.unwrap();
    Env::set("DB_URL", URL);
    Database::drop_database(&copy).await.unwrap();
    Database::raw(RawSql::unchecked(format!(
        "DROP DATABASE {source} WITH (FORCE)"
    )))
    .execute()
    .await
    .unwrap();
}

#[tokio::test]
async fn a_copy_refuses_a_database_with_someone_inside() {
    Env::set("DB_URL", URL);

    let source = unique();

    Database::create_database(&source).await.unwrap();

    // Someone inside the source, as an editor of SQL: the pool keeps its connection open.
    let source_url = format!("{}/{source}", URL.trim_end_matches("/athenna"));

    Env::set("DB_URL", &source_url);
    Database::raw("SELECT 1").execute().await.unwrap();

    athenna_common::__private::harness::enter();
    Env::set("APP_ENV", "test");

    let error = athenna_database::__private::copy_databases()
        .await
        .unwrap_err();

    assert!(error.to_string().contains("cargo nextest"), "{error}");

    Env::set("APP_ENV", "production");
    Database::close_all().await.unwrap();
    Env::set("DB_URL", URL);
    Database::raw(RawSql::unchecked(format!(
        "DROP DATABASE {source} WITH (FORCE)"
    )))
    .execute()
    .await
    .unwrap();
}

/// Only to check that `database = copy` compiles; the copies run above.
#[athenna_test::test(database = copy)]
#[ignore = "it copies the database of `.env.test`"]
async fn the_macro_takes_database_copy() {
    Database::raw("SELECT 1").execute().await.unwrap();
}

#[tokio::test]
async fn a_named_lock_holds_a_connection_of_its_own_and_ends_before_the_test() {
    harness();

    let table = table().await;
    let key = unique();
    let name = athenna_database::__private::test_lock_name(&key);
    let held = |name: String| {
        Database::raw(
            "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND granted \
             AND objsubid = 1 AND pid <> pg_backend_pid() \
             AND ((classid::int8 << 32) | objid::int8) = hashtextextended(?, 0)",
        )
        .bind(name)
        .scalar::<i64>()
    };

    insert(&table, "ana@example.com").execute().await.unwrap();
    Database::assert_query_count(2);

    let (seen, others, shared) = Database::lock(&key, async || {
        // The function sees the rows of the test: its queries go through its transaction.
        let seen = count(&table).await;
        let others = held(name.clone()).await?;
        // The tests of other processes never share the name of the lock.
        let shared = held(key.clone()).await?;

        Ok::<_, DatabaseError>((seen, others, shared))
    })
    .await
    .unwrap();

    // Only the queries of the function count, never the ones of the lock.
    Database::assert_query_count(3);

    // The lock ended with its own transaction, not with the one of the test.
    let again = Database::lock(&key, async || Ok::<_, DatabaseError>(true))
        .timeout(Duration::ZERO)
        .await
        .unwrap();

    Database::assert_query_count(0);
    assert_eq!(seen, 1);
    assert_eq!(others, 1);
    assert_eq!(shared, 0);
    assert!(again);
}

#[tokio::test]
async fn a_named_lock_first_in_a_test_opens_the_transaction_of_the_test_before_its_own() {
    harness();

    let key = unique();
    let name = athenna_database::__private::test_lock_name(&key);
    // The transaction of the test keeps a copy of the database from being made while a
    // connection of the test is in it: it must start before the one of the lock.
    let before = Database::lock(&key, async || {
        Database::raw(
            "SELECT (SELECT xact_start FROM pg_stat_activity WHERE pid = pg_backend_pid()) \
             < (SELECT activity.xact_start FROM pg_locks AS lock \
                JOIN pg_stat_activity AS activity ON activity.pid = lock.pid \
                WHERE lock.locktype = 'advisory' AND lock.granted AND lock.objsubid = 1 \
                AND ((lock.classid::int8 << 32) | lock.objid::int8) = hashtextextended(?, 0))",
        )
        .bind(name.clone())
        .scalar::<bool>()
        .await
    })
    .await
    .unwrap();

    assert!(before);
}

#[tokio::test]
async fn the_pages_of_a_test_count_and_read_in_its_transaction() {
    use athenna_common::stream::TryStreamExt;

    harness();

    let table = table().await;

    for email in ["ana@example.com", "lima@example.com", "rui@example.com"] {
        insert(&table, email).execute().await.unwrap();
    }

    let page = Database::table(&table)
        .order_by("id")
        .paginate(0, 2)
        .await
        .unwrap();

    assert_eq!(page.data.len(), 2);
    assert_eq!(page.meta.total_items, Some(3));

    let cursor = Database::table(&table)
        .order_by("id")
        .cursor_paginate(2)
        .await
        .unwrap();
    let next = Database::table(&table)
        .order_by("id")
        .cursor_paginate(2)
        .cursor(cursor.meta.next_cursor)
        .await
        .unwrap();

    assert_eq!(next.data[0]["email"], "rui@example.com");
    assert_eq!(next.meta.total_items, Some(3));

    let emails: Vec<Record> = Database::table(&table)
        .lazy_by_id_desc(2, "id")
        .try_collect()
        .await
        .unwrap();

    assert_eq!(emails[0]["email"], "rui@example.com");
    assert_eq!(emails.len(), 3);
}

/// The statement of a test runs in a savepoint: past its timeout, it fails alone, and the
/// test goes on with the `statement_timeout` of its transaction.
#[tokio::test]
async fn a_query_of_a_test_stops_past_its_timeout_and_the_test_goes_on() {
    harness();

    Database::raw("SELECT pg_sleep(0.01)")
        .timeout(Duration::from_secs(10))
        .execute()
        .await
        .unwrap();
    Database::assert_query_count(1);

    let stopped = Database::raw("SELECT pg_sleep(5)")
        .timeout(Duration::from_millis(100))
        .execute()
        .await;

    assert!(
        matches!(stopped, Err(DatabaseError::QueryTimeout { .. })),
        "{stopped:?}"
    );

    let setting: String = Database::raw("SELECT current_setting('statement_timeout')")
        .scalar()
        .await
        .unwrap();

    assert_eq!(setting, "0");
}
