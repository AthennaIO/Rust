//! `.timeout()` of a query against PostgreSQL: the statement stops past it, and the
//! `statement_timeout` of the connection, or of the transaction, stays as it was.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::future::IntoFuture;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use athenna_common::json;
use athenna_common::stream::TryStreamExt;
use athenna_database::QueryExecuted;
use athenna_database::prelude::*;
use common::{setup, setup_with, table};

/// A timeout that a sleep of 5 s passes: the query stops.
const SHORT: Duration = Duration::from_millis(100);
/// A timeout that no query of these tests reaches, even on a busy machine.
const LONG: Duration = Duration::from_secs(10);

/// The result of a query that must end by itself, well before a guard of 20 s: a query
/// without its timeout waits for the lock of the test until the guard.
async fn ended<T>(
    query: impl IntoFuture<Output = Result<T, DatabaseError>>,
) -> Result<T, DatabaseError> {
    tokio::time::timeout(Duration::from_secs(20), query.into_future())
        .await
        .expect("the query waited past its timeout")
}

fn timed_out<T>(result: &Result<T, DatabaseError>) -> bool {
    matches!(result, Err(DatabaseError::QueryTimeout { .. }))
}

/// The `statement_timeout` of where the next statement runs.
async fn current() -> Result<String, DatabaseError> {
    Database::raw("SELECT current_setting('statement_timeout')")
        .scalar()
        .await
}

/// A table of posts with ids from 1 to 3, and a transaction of another connection that
/// locks it, so every statement on it waits.
async fn locked() -> (String, Transaction) {
    let table = table("id bigint PRIMARY KEY, title text NOT NULL").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (id, title) SELECT id, 'post ' || id FROM generate_series(1, 3) AS id"
    )))
    .execute()
    .await
    .unwrap();

    let holder = Database::start_transaction().await.unwrap();

    holder
        .raw(RawSql::unchecked(format!(
            "LOCK TABLE {table} IN ACCESS EXCLUSIVE MODE"
        )))
        .execute()
        .await
        .unwrap();

    (table, holder)
}

#[tokio::test]
async fn a_raw_query_past_its_timeout_stops() {
    setup();

    let read = Database::raw("SELECT pg_sleep(5)")
        .timeout(SHORT)
        .fetch_all()
        .await;
    let written = Database::raw("SELECT pg_sleep(5)")
        .timeout(SHORT)
        .execute()
        .await;

    assert!(timed_out(&read), "{read:?}");
    assert!(timed_out(&written), "{written:?}");
    assert!(read.unwrap_err().to_string().contains("`.timeout()`"));

    let rows = Database::raw("SELECT 1 AS one FROM pg_sleep(0.01)")
        .timeout(LONG)
        .fetch_all()
        .await
        .unwrap();

    assert_eq!(rows.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_reads_and_the_writes_of_the_query_builder_stop_past_their_timeout() {
    setup();

    let (table, holder) = locked().await;
    let query = || Database::table(&table).timeout(SHORT);

    assert!(timed_out(&ended(query().find_many()).await));
    assert!(timed_out(&ended(query().count()).await));
    assert!(timed_out(
        &ended(
            query()
                .filter(col("id").eq(1))
                .update(json!({ "title": "Ana" }))
        )
        .await
    ));
    assert!(timed_out(
        &ended(query().filter(col("id").eq(2)).delete()).await
    ));
    assert!(timed_out(
        &ended(query().create(json!({ "id": 4, "title": "Lima" }))).await
    ));

    holder.rollback().await.unwrap();

    // Without the lock, in time.
    assert_eq!(
        Database::table(&table).timeout(LONG).count().await.unwrap(),
        3
    );

    common::drop(&table).await;
}

/// The count runs with the page, so it waits for the lock too: without the timeout, the
/// page would wait for it to the guard.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_pages_and_the_groups_stop_past_their_timeout() {
    setup();

    let (table, holder) = locked().await;
    let query = || Database::table(&table).order_by("id").timeout(SHORT);

    assert!(timed_out(&ended(query().paginate(0, 2)).await));
    assert!(timed_out(&ended(query().cursor_paginate(2)).await));

    let mut chunks = Database::table(&table).timeout(SHORT).chunk_by_id(2, "id");

    assert!(timed_out(&ended(chunks.try_next()).await));

    holder.rollback().await.unwrap();
    common::drop(&table).await;
}

/// A pool of one connection: each query runs on the same one.
#[tokio::test]
async fn outside_a_transaction_the_connection_keeps_its_statement_timeout() {
    setup_with(
        ConnectionConfig::postgres()
            .statement_timeout(Duration::from_secs(30))
            .pool(1, 1),
    );

    Database::raw("SELECT pg_sleep(0.01)")
        .timeout(LONG)
        .execute()
        .await
        .unwrap();

    assert_eq!(current().await.unwrap(), "30s");

    let stopped = Database::raw("SELECT pg_sleep(5)")
        .timeout(SHORT)
        .execute()
        .await;

    assert!(timed_out(&stopped));
    assert_eq!(current().await.unwrap(), "30s");
}

#[tokio::test]
async fn in_a_transaction_the_timeout_lasts_one_statement() {
    setup_with(ConnectionConfig::postgres().statement_timeout(Duration::from_secs(30)));

    let settings = Database::transaction(async || {
        let before = current().await?;

        Database::raw("SELECT pg_sleep(0.01)")
            .timeout(LONG)
            .execute()
            .await?;

        let after = current().await?;

        // Two in a row: the second one puts back the value of the transaction, not the
        // timeout of the first.
        Database::raw("SELECT pg_sleep(0.01)")
            .timeout(LONG)
            .execute()
            .await?;
        Database::raw("SELECT pg_sleep(0.01)")
            .timeout(LONG * 2)
            .execute()
            .await?;

        assert_eq!(current().await?, "30s");

        // A value that does not fit: the driver refuses it after the timeout is set, and
        // the transaction goes on.
        let refused = Database::raw("SELECT ?::int2")
            .bind(70_000)
            .timeout(SHORT)
            .fetch_all()
            .await;

        assert!(
            matches!(refused, Err(DatabaseError::InvalidValue { .. })),
            "{refused:?}"
        );

        Ok::<_, DatabaseError>((before, after, current().await?))
    })
    .await
    .unwrap();

    assert_eq!(settings, ("30s".into(), "30s".into(), "30s".into()));

    // Past the timeout, the statement fails, and so does the transaction, as with any error.
    let stopped = Database::transaction(async || {
        Database::raw("SELECT pg_sleep(5)")
            .timeout(SHORT)
            .execute()
            .await?;

        Ok::<_, DatabaseError>(())
    })
    .await;

    assert!(timed_out(&stopped), "{stopped:?}");
}

/// The future of a query is dropped before it ends, as by a timeout of the client: the
/// next statement of the transaction puts the old `statement_timeout` back first.
#[tokio::test]
async fn a_query_dropped_in_a_transaction_leaves_it_its_statement_timeout() {
    setup_with(ConnectionConfig::postgres().statement_timeout(Duration::from_secs(30)));

    let setting = Database::transaction(async || {
        let dropped = tokio::time::timeout(
            Duration::from_millis(50),
            Database::raw("SELECT pg_sleep(0.3)")
                .timeout(LONG)
                .execute(),
        )
        .await;

        assert!(
            dropped.is_err(),
            "the query ended before the client gave up on it"
        );

        current().await
    })
    .await
    .unwrap();

    assert_eq!(setting, "30s");
}

/// The old value goes back before the savepoint of a nested transaction: its rollback would
/// undo it there, and leave the timeout of the dropped query.
#[tokio::test]
async fn a_nested_transaction_that_fails_after_a_dropped_query_keeps_the_statement_timeout() {
    setup_with(ConnectionConfig::postgres().statement_timeout(Duration::from_secs(30)));

    let setting = Database::transaction(async || {
        let dropped = tokio::time::timeout(
            Duration::from_millis(50),
            Database::raw("SELECT pg_sleep(0.3)")
                .timeout(LONG)
                .execute(),
        )
        .await;

        assert!(
            dropped.is_err(),
            "the query ended before the client gave up on it"
        );

        let nested = Database::transaction(async || {
            Database::raw("SELECT 1 / 0").execute().await?;

            Ok::<_, DatabaseError>(())
        })
        .await;

        assert!(nested.is_err());

        current().await
    })
    .await
    .unwrap();

    assert_eq!(setting, "30s");
}

#[tokio::test]
async fn a_read_on_a_replica_stops_past_its_timeout() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    let answered: String = Database::raw("SELECT current_setting('application_name')")
        .timeout(LONG)
        .scalar()
        .await
        .unwrap();
    let stopped = Database::raw("SELECT pg_sleep(5)")
        .timeout(SHORT)
        .fetch_all()
        .await;

    assert_eq!(answered, "athenna-read");
    assert!(timed_out(&stopped), "{stopped:?}");
}

/// After a statement past its timeout, the transaction runs nothing but a `ROLLBACK TO` of
/// the application: it goes first, and the old value comes back after it.
#[tokio::test]
async fn a_rollback_to_of_the_application_recovers_from_a_statement_past_its_timeout() {
    setup_with(ConnectionConfig::postgres().statement_timeout(Duration::from_secs(30)));

    let setting = Database::transaction(async || {
        Database::raw("SAVEPOINT mine").execute().await?;

        let stopped = Database::raw("SELECT pg_sleep(5)")
            .timeout(SHORT)
            .execute()
            .await;

        assert!(timed_out(&stopped), "{stopped:?}");

        Database::raw("ROLLBACK TO SAVEPOINT mine")
            .execute()
            .await?;

        current().await
    })
    .await
    .unwrap();

    assert_eq!(setting, "30s");
}

/// The statements of the timeout take no snapshot: a `SET TRANSACTION` still works after them.
#[tokio::test]
async fn the_first_statement_of_a_transaction_may_set_it_with_a_timeout() {
    setup();

    let isolation: String = Database::transaction(async || {
        Database::raw("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .timeout(LONG)
            .execute()
            .await?;

        Database::raw("SELECT current_setting('transaction_isolation')")
            .scalar()
            .await
    })
    .await
    .unwrap();

    assert_eq!(isolation, "serializable");
}

/// Two connections keep a plan of the query, which goes stale when the column changes: the
/// second try runs on the connection of the first, whose plans are gone.
#[tokio::test]
async fn a_query_with_a_timeout_asks_the_types_again_after_a_column_changes() {
    setup_with(ConnectionConfig::postgres().pool(2, 2));

    let table = table("id text").await;
    let select = RawSql::unchecked(format!(
        "SELECT count(*) FROM {table}, pg_sleep(0.2) WHERE id = ?"
    ));
    let find = |id: &'static str| {
        Database::raw(select.clone())
            .bind(id)
            .timeout(LONG)
            .scalar::<i64>()
    };

    // At the same time, so each connection prepares the query.
    let (first, second) = tokio::join!(find("a"), find("b"));

    assert_eq!((first.unwrap(), second.unwrap()), (0, 0));

    Database::raw(RawSql::unchecked(format!(
        "ALTER TABLE {table} ALTER COLUMN id TYPE uuid USING NULL"
    )))
    .execute()
    .await
    .unwrap();

    let found = find("0194d4d6-6f6c-7cc4-9a43-6b0b1bdb2f50").await.unwrap();

    assert_eq!(found, 0);

    common::drop(&table).await;
}

#[tokio::test]
async fn the_extra_statements_of_a_timeout_stay_out_of_the_log() {
    setup();

    let sql: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = sql.clone();

    Database::listen(move |query: &QueryExecuted| kept.lock().unwrap().push(query.sql.clone()));

    Database::raw("SELECT 1")
        .timeout(LONG)
        .execute()
        .await
        .unwrap();
    Database::transaction(async || {
        Database::raw("SELECT 2").timeout(LONG).execute().await?;

        Ok::<_, DatabaseError>(())
    })
    .await
    .unwrap();

    let sql = sql.lock().unwrap().clone();

    assert_eq!(sql, ["SELECT 1", "SELECT 2"]);
}

#[tokio::test]
async fn a_statement_that_runs_outside_a_transaction_refuses_a_timeout() {
    setup();

    let table = table("id bigint").await;
    let error = Database::raw(RawSql::unchecked(format!("VACUUM {table}")))
        .timeout(LONG)
        .execute()
        .await
        .unwrap_err();

    assert!(
        matches!(&error, DatabaseError::InvalidSql { reason } if reason.contains("outside a transaction")),
        "{error:?}"
    );

    common::drop(&table).await;
}
