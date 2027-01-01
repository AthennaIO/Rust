//! The driver `postgres` behind a real PgBouncer in transaction mode, with one connection to
//! PostgreSQL that every client shares: `cargo xtask postgres` starts it in the port 26432.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use athenna_common::Exception;
use athenna_config::Config;
use athenna_database::prelude::*;

const PGBOUNCER: &str = "postgres://athenna:athenna@127.0.0.1:26432/athenna";

/// The connection `postgres` behind the PgBouncer, with these options.
fn behind_pgbouncer(connection: ConnectionConfig) {
    Config::set(
        "database.connections.postgres",
        connection.pooler(true).url(PGBOUNCER.into()),
    )
    .unwrap();
}

#[tokio::test]
async fn clients_that_share_one_connection_of_postgres_never_mix_their_statements() {
    behind_pgbouncer(ConnectionConfig::postgres().pool(1, 4));

    // The same SQL with values of other types: a named statement of one client would reach
    // the other, on the same connection of PostgreSQL.
    let queries: Vec<_> = (0..40_i64)
        .map(|index| {
            tokio::spawn(async move {
                if index % 2 == 0 {
                    let value: i64 = Database::raw("SELECT ?::int8 + 1")
                        .bind(index)
                        .scalar()
                        .await
                        .unwrap();

                    assert_eq!(value, index + 1);
                } else {
                    let value: String = Database::raw("SELECT ?::text || '!'")
                        .bind(format!("Ana {index}"))
                        .scalar()
                        .await
                        .unwrap();

                    assert_eq!(value, format!("Ana {index}!"));
                }
            })
        })
        .collect();

    for query in queries {
        query.await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_transactions_at_once_keep_their_statements_apart() {
    behind_pgbouncer(ConnectionConfig::postgres().pool(1, 2));

    let table = common::table("name text").await;
    let write = |name: &'static str, fails: bool| {
        let insert = format!("INSERT INTO {table} (name) VALUES (?)");

        tokio::spawn(async move {
            Database::transaction(async || {
                Database::raw(RawSql::unchecked(insert.clone()))
                    .bind(name)
                    .execute()
                    .await?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                Database::raw(RawSql::unchecked(insert.clone()))
                    .bind(name)
                    .execute()
                    .await?;

                if fails {
                    Database::raw("SELECT 1 / 0").execute().await?;
                }

                Ok::<(), DatabaseError>(())
            })
            .await
        })
    };
    let kept = write("Ana", false);
    let undone = write("Lima", true);

    assert!(kept.await.unwrap().is_ok());
    assert!(undone.await.unwrap().is_err());

    let names: Vec<String> = Database::raw(RawSql::unchecked(format!("SELECT name FROM {table}")))
        .fetch_all()
        .await
        .unwrap()
        .iter()
        .map(|record| record.get("name").unwrap())
        .collect();

    assert_eq!(names, ["Ana", "Ana"]);

    common::drop(&table).await;
}

#[tokio::test]
async fn the_timeout_of_a_statement_reaches_postgres() {
    behind_pgbouncer(ConnectionConfig::postgres().statement_timeout(Duration::from_millis(100)));

    let error = Database::raw("SELECT pg_sleep(1)")
        .execute()
        .await
        .unwrap_err();

    assert_eq!(Exception::from(error).code, "E_QUERY_TIMEOUT");
}

#[tokio::test]
async fn a_database_is_created_and_dropped() {
    behind_pgbouncer(ConnectionConfig::postgres());

    let database = common::unique();

    Database::create_database(&database).await.unwrap();
    assert!(Database::has_database(&database).await.unwrap());

    Database::drop_database(&database).await.unwrap();
    assert!(!Database::has_database(&database).await.unwrap());
}

#[tokio::test]
async fn a_named_lock_ends_with_its_transaction_behind_pgbouncer() {
    behind_pgbouncer(ConnectionConfig::postgres().statement_timeout(Duration::from_millis(100)));

    let key = common::unique();
    // The function queries nothing: the lock holds the one connection of PostgreSQL.
    let first = Database::lock(&key, async || Ok::<_, DatabaseError>(1))
        .timeout(Duration::from_secs(1))
        .await
        .unwrap();
    let second = Database::lock(&key, async || Ok::<_, DatabaseError>(2))
        .timeout(Duration::ZERO)
        .await
        .unwrap();

    assert_eq!((first, second), (1, 2));
}

/// The `SET LOCAL` of the timeout ends with its transaction: the connection of PostgreSQL,
/// which every client shares, keeps none.
#[tokio::test]
async fn a_query_behind_the_pooler_stops_past_its_timeout_and_leaves_no_setting() {
    behind_pgbouncer(ConnectionConfig::postgres().pool(1, 1));

    let stopped = Database::raw("SELECT pg_sleep(5)")
        .timeout(Duration::from_millis(100))
        .execute()
        .await;

    assert!(
        matches!(stopped, Err(DatabaseError::QueryTimeout { .. })),
        "{stopped:?}"
    );

    let setting =
        || Database::raw("SELECT current_setting('statement_timeout')").scalar::<String>();
    let inside = Database::transaction(async || {
        Database::raw("SELECT pg_sleep(0.01)")
            .timeout(Duration::from_secs(10))
            .execute()
            .await?;

        setting().await
    })
    .await
    .unwrap();

    assert_eq!((inside, setting().await.unwrap()), ("0".into(), "0".into()));
}
