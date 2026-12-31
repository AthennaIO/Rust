//! The transactions of the driver `postgres`: commits, rollbacks, savepoints, functions
//! after the commit, retries and cancels.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use athenna_database::Raw;
use athenna_database::prelude::*;
use common::{drop, setup, setup_with, table};

async fn count(table: &str) -> i64 {
    Database::raw(RawSql::unchecked(format!("SELECT count(*) FROM {table}")))
        .scalar()
        .await
        .unwrap()
}

fn insert(table: &str, name: &'static str) -> Raw {
    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (name) VALUES (?)"
    )))
    .bind(name)
}

#[tokio::test]
async fn ok_commits_and_err_rolls_back() {
    setup();

    let table = table("name text").await;

    Database::transaction(async || insert(&table, "Ana").execute().await)
        .await
        .unwrap();

    let failed = Database::transaction(async || {
        insert(&table, "Lima").execute().await?;

        Err::<(), DatabaseError>(DatabaseError::NotFoundData {
            connection: "postgres".into(),
        })
    })
    .await;

    assert!(failed.is_err());
    assert_eq!(count(&table).await, 1);

    drop(&table).await;
}

#[tokio::test]
async fn a_nested_transaction_is_a_savepoint() {
    setup();

    let table = table("name text").await;

    Database::transaction(async || {
        insert(&table, "Ana").execute().await?;

        let inner = Database::transaction(async || {
            insert(&table, "Lima").execute().await?;

            Err::<(), DatabaseError>(DatabaseError::NotFoundData {
                connection: "postgres".into(),
            })
        })
        .await;

        assert!(inner.is_err());

        Database::transaction(async || insert(&table, "Bia").execute().await).await?;

        Ok::<(), DatabaseError>(())
    })
    .await
    .unwrap();

    let names: Vec<String> = Database::raw(RawSql::unchecked(format!(
        "SELECT name FROM {table} ORDER BY name"
    )))
    .fetch_all()
    .await
    .unwrap()
    .iter()
    .map(|row| row.get("name").unwrap())
    .collect();

    assert_eq!(names, ["Ana", "Bia"]);

    drop(&table).await;
}

#[tokio::test]
async fn two_nested_transactions_at_once_never_mix() {
    setup();

    let table = table("name text").await;

    Database::transaction(async || {
        let (ok, failed) = tokio::join!(
            Database::transaction(async || {
                insert(&table, "Ana").execute().await?;
                tokio::time::sleep(Duration::from_millis(20)).await;
                insert(&table, "Lima").execute().await
            }),
            Database::transaction(async || {
                insert(&table, "Bia").execute().await?;
                tokio::time::sleep(Duration::from_millis(20)).await;

                Err::<u64, DatabaseError>(DatabaseError::NotFoundData {
                    connection: "postgres".into(),
                })
            }),
        );

        assert!(ok.is_ok());
        assert!(failed.is_err());

        Ok::<(), DatabaseError>(())
    })
    .await
    .unwrap();

    assert_eq!(count(&table).await, 2);

    drop(&table).await;
}

#[tokio::test]
async fn after_commit_runs_only_after_the_commit() {
    setup();

    let table = table("name text").await;
    let runs = Arc::new(AtomicU32::new(0));
    let counter = |runs: &Arc<AtomicU32>| {
        let runs = runs.clone();

        move || async move {
            runs.fetch_add(1, Ordering::SeqCst);
        }
    };

    // Without a transaction, at once.
    Database::after_commit(counter(&runs)).await;
    assert_eq!(runs.load(Ordering::SeqCst), 1);

    Database::transaction(async || {
        Database::after_commit(counter(&runs)).await;

        // A nested one that rolls back forgets its functions.
        let _ = Database::transaction(async || {
            Database::after_commit(counter(&runs)).await;

            Err::<(), DatabaseError>(DatabaseError::NotFoundData {
                connection: "postgres".into(),
            })
        })
        .await;

        // A nested one that commits gives them to its parent.
        Database::transaction(async || {
            Database::after_commit(counter(&runs)).await;

            Ok::<(), DatabaseError>(())
        })
        .await?;

        assert_eq!(runs.load(Ordering::SeqCst), 1);

        Ok::<(), DatabaseError>(())
    })
    .await
    .unwrap();

    assert_eq!(runs.load(Ordering::SeqCst), 3);

    let _ = Database::transaction(async || {
        Database::after_commit(counter(&runs)).await;

        Err::<(), DatabaseError>(DatabaseError::NotFoundData {
            connection: "postgres".into(),
        })
    })
    .await;

    assert_eq!(runs.load(Ordering::SeqCst), 3);

    drop(&table).await;
}

#[tokio::test]
async fn a_transaction_of_start_transaction_commits_or_rolls_back() {
    setup();

    let table = table("name text").await;
    let committed = Database::start_transaction().await.unwrap();
    let rolled_back = Database::start_transaction().await.unwrap();
    let dropped = Database::start_transaction().await.unwrap();
    let sql = RawSql::unchecked(format!("INSERT INTO {table} (name) VALUES (?)"));

    committed
        .raw(sql.clone())
        .bind("Ana")
        .execute()
        .await
        .unwrap();
    rolled_back
        .raw(sql.clone())
        .bind("Lima")
        .execute()
        .await
        .unwrap();
    dropped.raw(sql).bind("Bia").execute().await.unwrap();

    // Outside of it, nothing yet.
    assert_eq!(count(&table).await, 0);

    committed.commit().await.unwrap();
    rolled_back.rollback().await.unwrap();
    std::mem::drop(dropped);

    assert_eq!(count(&table).await, 1);

    drop(&table).await;
}

#[tokio::test]
async fn a_cancelled_transaction_rolls_back_and_frees_its_connection() {
    setup_with(ConnectionConfig::postgres().pool(1, 1));

    let table = table("name text").await;
    let cancelled = tokio::time::timeout(
        Duration::from_millis(100),
        Database::transaction(async || {
            insert(&table, "Ana").execute().await?;
            tokio::time::sleep(Duration::from_secs(5)).await;

            Ok::<(), DatabaseError>(())
        })
        .into_future(),
    )
    .await;

    assert!(cancelled.is_err());

    // The only connection of the pool is free, and outside any transaction: a savepoint
    // needs one.
    let outside = Database::raw("SAVEPOINT probe")
        .execute()
        .await
        .unwrap_err();

    assert!(matches!(outside, DatabaseError::Query { code: Some(code), .. } if code == "25P01"));
    assert_eq!(count(&table).await, 0);

    drop(&table).await;
}

#[tokio::test]
async fn a_cancelled_nested_transaction_is_undone_and_the_parent_goes_on() {
    setup_with(ConnectionConfig::postgres().pool(1, 1));

    let table = table("name text").await;

    Database::transaction(async || {
        insert(&table, "Ana").execute().await?;

        let cancelled = tokio::time::timeout(
            Duration::from_millis(100),
            Database::transaction(async || {
                insert(&table, "Lima").execute().await?;
                tokio::time::sleep(Duration::from_secs(5)).await;

                Ok::<(), DatabaseError>(())
            })
            .into_future(),
        )
        .await;

        assert!(cancelled.is_err());

        insert(&table, "Bia").execute().await
    })
    .await
    .unwrap();

    let names: Vec<String> = Database::raw(RawSql::unchecked(format!(
        "SELECT name FROM {table} ORDER BY name"
    )))
    .fetch_all()
    .await
    .unwrap()
    .iter()
    .map(|row| row.get("name").unwrap())
    .collect();

    assert_eq!(names, ["Ana", "Bia"]);

    drop(&table).await;
}

#[tokio::test]
async fn attempts_run_the_function_again_after_a_conflict() {
    setup();

    let table = table("name text").await;
    let tries = AtomicU32::new(0);

    Database::transaction(async || {
        insert(&table, "Ana").execute().await?;

        if tries.fetch_add(1, Ordering::SeqCst) == 0 {
            Database::raw("DO $$ BEGIN RAISE EXCEPTION 'conflict' USING ERRCODE = '40001'; END $$")
                .execute()
                .await?;
        }

        Ok::<(), DatabaseError>(())
    })
    .attempts(3)
    .await
    .unwrap();

    assert_eq!(tries.load(Ordering::SeqCst), 2);
    assert_eq!(count(&table).await, 1);

    drop(&table).await;
}

#[tokio::test]
async fn the_options_of_a_transaction_reach_the_database() {
    setup();

    let table = table("name text").await;
    let isolation: String =
        Database::transaction(async || Database::raw("SHOW transaction_isolation").scalar().await)
            .isolation(Isolation::Serializable)
            .await
            .unwrap();
    let write = Database::transaction(async || insert(&table, "Ana").execute().await)
        .read_only()
        .await
        .unwrap_err();

    assert_eq!(isolation, "serializable");
    assert!(matches!(write, DatabaseError::Query { code: Some(code), .. } if code == "25006"));

    drop(&table).await;
}

#[tokio::test]
async fn outside_transaction_keeps_what_it_does() {
    setup();

    let table = table("name text").await;
    let failed = Database::transaction(async || {
        insert(&table, "Ana").execute().await?;
        Database::outside_transaction(async || insert(&table, "audit").execute().await).await?;

        Err::<(), DatabaseError>(DatabaseError::NotFoundData {
            connection: "postgres".into(),
        })
    })
    .await;

    assert!(failed.is_err());
    assert_eq!(count(&table).await, 1);

    drop(&table).await;
}

#[tokio::test]
async fn a_spawned_task_runs_outside_the_transaction() {
    setup();

    let table = table("name text").await;
    let spawned_table = table.clone();
    let failed = Database::transaction(async || {
        let table = spawned_table.clone();

        tokio::spawn(async move { insert(&table, "Ana").execute().await })
            .await
            .unwrap()?;

        Err::<(), DatabaseError>(DatabaseError::NotFoundData {
            connection: "postgres".into(),
        })
    })
    .await;

    assert!(failed.is_err());
    assert_eq!(count(&table).await, 1);

    drop(&table).await;
}

#[tokio::test]
async fn a_failure_that_the_function_ignores_still_fails_the_transaction() {
    setup();

    let table = table("name text UNIQUE").await;
    let ran = Arc::new(AtomicU32::new(0));
    let after = ran.clone();
    let error = Database::transaction(async || {
        insert(&table, "Ana").execute().await?;

        // PostgreSQL aborts the transaction here, and turns a commit into a rollback.
        let _ = insert(&table, "Ana").execute().await;

        let after = after.clone();

        Database::after_commit(async move || {
            after.fetch_add(1, Ordering::SeqCst);
        })
        .await;

        Ok::<(), DatabaseError>(())
    })
    .await
    .unwrap_err();

    assert!(matches!(&error, DatabaseError::Query { code: Some(code), .. } if code == "25P02"));
    assert!(error.to_string().contains("rolled back"));
    assert_eq!(ran.load(Ordering::SeqCst), 0);
    assert_eq!(count(&table).await, 0);

    let trx = Database::start_transaction().await.unwrap();
    let _ = trx.raw("SELECT 1/0").execute().await;

    assert!(trx.commit().await.is_err());

    drop(&table).await;
}

#[tokio::test]
async fn a_nested_failure_that_is_ignored_undoes_only_the_savepoint() {
    setup();

    let table = table("name text UNIQUE").await;

    Database::transaction(async || {
        insert(&table, "Ana").execute().await?;

        let nested = Database::transaction(async || {
            insert(&table, "Lima").execute().await?;
            let _ = insert(&table, "Ana").execute().await;

            Ok::<(), DatabaseError>(())
        })
        .await;

        assert!(nested.is_err());

        // The savepoint was undone, so the parent may go on.
        insert(&table, "Bia").execute().await
    })
    .await
    .unwrap();

    assert_eq!(count(&table).await, 2);

    drop(&table).await;
}

#[tokio::test]
async fn attempts_run_the_function_again_after_a_conflict_in_the_commit() {
    setup();

    let table = table("name text").await;
    let sequence = common::unique();
    let check = common::unique();

    // A trigger that runs in the commit, and fails the first time with a conflict.
    for sql in [
        format!("CREATE SEQUENCE {sequence}"),
        format!(
            "CREATE FUNCTION {check}() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
               IF nextval('{sequence}') = 1 THEN
                 RAISE EXCEPTION 'conflict' USING ERRCODE = '40001';
               END IF;
               RETURN NULL;
             END $$"
        ),
        format!(
            "CREATE CONSTRAINT TRIGGER {check} AFTER INSERT ON {table}
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION {check}()"
        ),
    ] {
        Database::raw(RawSql::unchecked(sql))
            .execute()
            .await
            .unwrap();
    }

    let tries = AtomicU32::new(0);

    Database::transaction(async || {
        tries.fetch_add(1, Ordering::SeqCst);
        insert(&table, "Ana").execute().await.map(|_| ())
    })
    .attempts(2)
    .await
    .unwrap();

    assert_eq!(tries.load(Ordering::SeqCst), 2);
    assert_eq!(count(&table).await, 1);

    drop(&table).await;
    Database::raw(RawSql::unchecked(format!("DROP FUNCTION {check} CASCADE")))
        .execute()
        .await
        .unwrap();
    Database::raw(RawSql::unchecked(format!("DROP SEQUENCE {sequence}")))
        .execute()
        .await
        .unwrap();
}

#[tokio::test]
async fn a_transaction_cancelled_in_the_middle_of_a_query_rolls_back() {
    setup_with(ConnectionConfig::postgres().pool(1, 1));

    let table = table("name text").await;
    let cancelled = tokio::time::timeout(
        Duration::from_millis(200),
        Database::transaction(async || {
            insert(&table, "Ana").execute().await?;
            Database::raw("SELECT pg_sleep(1)")
                .execute()
                .await
                .map(|_| ())
        })
        .into_future(),
    )
    .await;

    assert!(cancelled.is_err());

    let outside = Database::raw("SAVEPOINT probe")
        .execute()
        .await
        .unwrap_err();

    assert!(matches!(outside, DatabaseError::Query { code: Some(code), .. } if code == "25P01"));
    assert_eq!(count(&table).await, 0);

    drop(&table).await;
}

#[tokio::test]
async fn a_nested_transaction_cancelled_in_the_middle_of_a_query_is_undone() {
    setup_with(ConnectionConfig::postgres().pool(1, 1));

    let table = table("name text").await;

    Database::transaction(async || {
        insert(&table, "Ana").execute().await?;

        let cancelled = tokio::time::timeout(
            Duration::from_millis(200),
            Database::transaction(async || {
                insert(&table, "Lima").execute().await?;
                Database::raw("SELECT pg_sleep(1)")
                    .execute()
                    .await
                    .map(|_| ())
            })
            .into_future(),
        )
        .await;

        assert!(cancelled.is_err());

        insert(&table, "Bia").execute().await
    })
    .await
    .unwrap();

    assert_eq!(count(&table).await, 2);

    drop(&table).await;
}

#[tokio::test]
async fn a_stale_type_inside_a_transaction_returns_the_first_error() {
    setup_with(ConnectionConfig::postgres().pool(1, 1));

    let table = table("id text").await;
    let select = RawSql::unchecked(format!("SELECT count(*) FROM {table} WHERE id = ?"));

    Database::raw(select.clone())
        .bind("a")
        .scalar::<i64>()
        .await
        .unwrap();
    Database::raw(RawSql::unchecked(format!(
        "ALTER TABLE {table} ALTER COLUMN id TYPE uuid USING NULL"
    )))
    .execute()
    .await
    .unwrap();

    let error = Database::transaction(async || {
        Database::raw(select.clone())
            .bind("0194d4d6-6f6c-7cc4-9a43-6b0b1bdb2f50")
            .scalar::<i64>()
            .await
    })
    .await
    .unwrap_err();

    assert!(
        matches!(&error, DatabaseError::Query { code: Some(code), .. } if code != "25P02"),
        "{error:?}"
    );

    // The types were forgotten, so the next transaction works.
    let found = Database::transaction(async || {
        Database::raw(select.clone())
            .bind("0194d4d6-6f6c-7cc4-9a43-6b0b1bdb2f50")
            .scalar::<i64>()
            .await
    })
    .await
    .unwrap();

    assert_eq!(found, 0);

    drop(&table).await;
}

#[tokio::test]
async fn a_failure_undone_by_the_function_itself_lets_the_transaction_commit() {
    setup();

    let table = table("name text UNIQUE").await;

    Database::transaction(async || {
        insert(&table, "Ana").execute().await?;
        Database::raw("SAVEPOINT mine").execute().await?;

        let _ = insert(&table, "Ana").execute().await;

        Database::raw("ROLLBACK TO SAVEPOINT mine")
            .execute()
            .await?;
        insert(&table, "Lima").execute().await
    })
    .await
    .unwrap();

    assert_eq!(count(&table).await, 2);

    drop(&table).await;
}

#[tokio::test]
async fn truncate_and_drop_table_of_a_transaction_are_undone_by_its_rollback() {
    setup();

    let table = table("name text").await;
    let insert = RawSql::unchecked(format!("INSERT INTO {table} (name) VALUES ('Ana')"));

    Database::raw(insert).execute().await.unwrap();

    let trx = Database::start_transaction().await.unwrap();

    trx.truncate(&table).await.unwrap();
    trx.drop_table(&table).await.unwrap();
    assert!(trx.drop_table(&table).await.is_ok());
    trx.rollback().await.unwrap();

    assert_eq!(count(&table).await, 1);

    let trx = Database::start_transaction().await.unwrap();

    trx.truncate(&table).await.unwrap();
    trx.commit().await.unwrap();

    assert_eq!(count(&table).await, 0);

    let trx = Database::start_transaction().await.unwrap();

    trx.drop_table(&table).await.unwrap();
    trx.commit().await.unwrap();

    assert!(!Database::has_table(&table).await.unwrap());
}
