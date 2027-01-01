//! The locks against PostgreSQL: of the rows a query reads, as `for_update()`, and by name,
//! as `Database::lock()`. Each test uses tables and names of its own, as tests run at the
//! same time in one database, and it waits for the other transaction by looking at
//! `pg_locks`, never by sleeping.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use athenna_config::Config;
use athenna_database::Connection;
use athenna_database::prelude::*;
use common::{URL, setup, setup_with, table, unique};
use serde_json::json;
use tokio::sync::oneshot;

/// A table of users with Ana, 1, and Lima, 2.
async fn users() -> String {
    setup();

    let table = table("id serial PRIMARY KEY, name text NOT NULL").await;

    Database::table(&table)
        .create_many(json!([{ "name": "Ana" }, { "name": "Lima" }]))
        .await
        .unwrap();
    table
}

/// Whether a row was locked by another transaction, the error of `no_wait()` and of
/// `lock_timeout`.
fn locked(error: &DatabaseError) -> bool {
    matches!(error, DatabaseError::Query { code: Some(code), .. } if code == "55P03")
}

/// The ids of the rows.
fn ids(rows: &[Record]) -> Vec<i32> {
    rows.iter()
        .map(|row| row.get::<i32>("id").unwrap())
        .collect()
}

/// How many transactions hold the lock of the name, and how many wait for it.
async fn lock_state(key: &str) -> (i64, i64) {
    let state = Database::raw(
        "SELECT count(*) FILTER (WHERE granted) AS held, count(*) FILTER (WHERE NOT granted) AS waiting \
         FROM pg_locks WHERE locktype = 'advisory' AND objsubid = 1 \
         AND ((classid::int8 << 32) | objid::int8) = hashtextextended(?, 0)",
    )
    .bind(key.to_string())
    .fetch_one()
    .await
    .unwrap();

    (state.get("held").unwrap(), state.get("waiting").unwrap())
}

/// Wait until the lock of the name is held and waited for so many times.
async fn until(key: &str, held: i64, waiting: i64) {
    let started = Instant::now();

    while lock_state(key).await != (held, waiting) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the lock never reached {held} held and {waiting} waiting"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A lock of the name held by a task until `release` sends: wait for `held` first.
fn holder(
    key: &str,
) -> (
    oneshot::Receiver<()>,
    oneshot::Sender<()>,
    tokio::task::JoinHandle<()>,
) {
    let (held, is_held) = oneshot::channel();
    let (release, released) = oneshot::channel::<()>();
    let key = key.to_string();
    let task = tokio::spawn(async move {
        Database::lock(key, move || async move {
            held.send(()).unwrap();
            released.await.unwrap();
            Ok::<(), DatabaseError>(())
        })
        .await
        .unwrap();
    });

    (is_held, release, task)
}

#[tokio::test]
async fn for_update_locks_the_rows_until_the_end_of_the_transaction() {
    let table = users().await;

    let one = Database::start_transaction().await.unwrap();
    let ana = one
        .table(&table)
        .filter(col("id").eq(1))
        .for_update()
        .find()
        .await
        .unwrap()
        .unwrap();

    let two = Database::start_transaction().await.unwrap();
    let error = two
        .table(&table)
        .filter(col("id").eq(1))
        .for_update()
        .no_wait()
        .find()
        .await
        .unwrap_err();
    let lima = two
        .table(&table)
        .filter(col("id").eq(2))
        .for_update()
        .no_wait()
        .find()
        .await;

    two.rollback().await.unwrap();
    one.commit().await.unwrap();

    let after = Database::transaction(async || {
        Database::table(&table)
            .filter(col("id").eq(1))
            .for_update()
            .no_wait()
            .find()
            .await
    })
    .await
    .unwrap();

    assert_eq!(ana.get::<String>("name").unwrap(), "Ana");
    assert!(locked(&error), "{error:?}");
    // A failure ends the transaction: PostgreSQL refuses the next statement.
    assert!(lima.is_err());
    assert!(after.is_some());
    common::drop(&table).await;
}

#[tokio::test]
async fn for_share_lets_others_read_and_share_the_rows_but_not_lock_them_to_write() {
    let table = users().await;

    let one = Database::start_transaction().await.unwrap();
    let two = Database::start_transaction().await.unwrap();
    let three = Database::start_transaction().await.unwrap();
    let shared = |trx: &Transaction| trx.table(&table).filter(col("id").eq(1)).for_share();

    let first = shared(&one).find().await.unwrap().unwrap();
    let second = shared(&two).find().await.unwrap().unwrap();
    let write = three
        .table(&table)
        .filter(col("id").eq(1))
        .for_no_key_update()
        .no_wait()
        .find()
        .await
        .unwrap_err();

    three.rollback().await.unwrap();
    one.commit().await.unwrap();
    two.commit().await.unwrap();

    assert_eq!(first.get::<i32>("id").unwrap(), 1);
    assert_eq!(second.get::<i32>("id").unwrap(), 1);
    assert!(locked(&write), "{write:?}");
    common::drop(&table).await;
}

#[tokio::test]
async fn skip_locked_leaves_out_the_rows_locked_by_other_transactions() {
    let table = users().await;

    let one = Database::start_transaction().await.unwrap();

    one.table(&table)
        .filter(col("id").eq(1))
        .for_update()
        .find()
        .await
        .unwrap();

    let two = Database::start_transaction().await.unwrap();
    let rows = two
        .table(&table)
        .order_by("id")
        .for_update()
        .skip_locked()
        .find_many()
        .await
        .unwrap();

    two.commit().await.unwrap();
    one.commit().await.unwrap();

    assert_eq!(ids(&rows), [2]);
    common::drop(&table).await;
}

#[tokio::test]
async fn no_wait_fails_at_once_and_is_not_the_timeout_of_a_named_lock() {
    let table = users().await;

    let one = Database::start_transaction().await.unwrap();

    one.table(&table)
        .filter(col("id").eq(1))
        .for_update()
        .find()
        .await
        .unwrap();

    let two = Database::start_transaction().await.unwrap();
    let started = Instant::now();
    let error = two
        .table(&table)
        .filter(col("id").eq(1))
        .no_wait()
        .find()
        .await
        .unwrap_err();

    two.rollback().await.unwrap();
    one.commit().await.unwrap();

    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(locked(&error), "{error:?}");
    assert!(!matches!(error, DatabaseError::LockTimeout { .. }));
    common::drop(&table).await;
}

#[tokio::test]
async fn for_no_key_update_lets_a_row_that_points_to_it_in_and_for_update_does_not() {
    let customers = users().await;
    let orders = table(&format!(
        "id serial PRIMARY KEY, customer_id int NOT NULL REFERENCES {customers} (id)"
    ))
    .await;

    // The insert of another transaction, which gives up after 200 ms of waiting.
    let insert = async || {
        let other = Database::start_transaction().await.unwrap();

        other
            .raw("SELECT set_config('lock_timeout', '200ms', true)")
            .execute()
            .await
            .unwrap();

        let inserted = other
            .table(&orders)
            .create(json!({ "customer_id": 1 }))
            .await;

        other.rollback().await.unwrap();
        inserted
    };

    let one = Database::start_transaction().await.unwrap();

    one.table(&customers)
        .filter(col("id").eq(1))
        .for_no_key_update()
        .find()
        .await
        .unwrap();

    let through = insert().await;

    one.commit().await.unwrap();

    let two = Database::start_transaction().await.unwrap();

    two.table(&customers)
        .filter(col("id").eq(1))
        .for_update()
        .find()
        .await
        .unwrap();

    let blocked = insert().await.unwrap_err();

    two.commit().await.unwrap();

    assert!(through.is_ok(), "{through:?}");
    assert!(locked(&blocked), "{blocked:?}");
    common::drop(&orders).await;
    common::drop(&customers).await;
}

#[tokio::test]
async fn lock_only_locks_the_rows_of_one_table_of_a_join() {
    let customers = users().await;
    let orders = table(&format!(
        "id serial PRIMARY KEY, customer_id int NOT NULL REFERENCES {customers} (id)"
    ))
    .await;

    Database::table(&orders)
        .create(json!({ "customer_id": 1 }))
        .await
        .unwrap();

    let one = Database::start_transaction().await.unwrap();
    let order = one
        .table(format!("{orders} as o"))
        .join(
            format!("{customers} as c"),
            col("c.id").eq(col("o.customer_id")),
        )
        .select(["o.id", "c.name"])
        .for_update()
        .lock_only(["o"])
        .find()
        .await
        .unwrap()
        .unwrap();

    let two = Database::start_transaction().await.unwrap();
    let customer = two
        .table(&customers)
        .filter(col("id").eq(1))
        .for_update()
        .no_wait()
        .find()
        .await;

    two.rollback().await.unwrap();

    let three = Database::start_transaction().await.unwrap();
    let locked_order = three
        .table(&orders)
        .filter(col("id").eq(1))
        .for_update()
        .no_wait()
        .find()
        .await
        .unwrap_err();

    three.rollback().await.unwrap();
    one.commit().await.unwrap();

    assert_eq!(order.get::<String>("name").unwrap(), "Ana");
    assert!(customer.is_ok_and(|customer| customer.is_some()));
    assert!(locked(&locked_order), "{locked_order:?}");
    common::drop(&orders).await;
    common::drop(&customers).await;
}

#[tokio::test]
async fn an_aggregate_exists_and_pluck_of_a_lock_lock_the_rows_they_read() {
    let table = users().await;

    // Each read in a transaction of its own, which another one finds locked.
    for read in ["count", "sum", "exists", "pluck"] {
        let one = Database::start_transaction().await.unwrap();
        // The order uses an alias of the select, which stays.
        let query = one
            .table(&table)
            .select(["id", "name as n"])
            .order_by_desc("n")
            .for_update();
        let answer = match read {
            "count" => json!(query.count().await.unwrap()),
            "sum" => json!(query.sum::<i64>("id").await.unwrap()),
            "exists" => json!(query.exists().await.unwrap()),
            _ => json!(query.pluck::<String>("n").await.unwrap()),
        };

        let two = Database::start_transaction().await.unwrap();
        let lima = two
            .table(&table)
            .filter(col("id").eq(2))
            .no_wait()
            .find()
            .await;

        two.rollback().await.unwrap();
        one.commit().await.unwrap();

        let expected = match read {
            "count" => json!(2),
            "sum" => json!(3),
            "exists" => json!(true),
            _ => json!("Lima"),
        };

        assert_eq!(answer, expected, "{read}");
        // Lima is first in the order, so even `exists()` and `pluck()` lock her.
        assert!(lima.as_ref().is_err_and(locked), "{read}: {lima:?}");
    }

    common::drop(&table).await;
}

#[tokio::test]
async fn two_workers_take_different_rows_with_a_subquery_that_skips_locked_rows() {
    setup();

    let jobs = table("id serial PRIMARY KEY, reserved boolean NOT NULL DEFAULT false").await;

    Database::table(&jobs)
        .create_many(json!([{ "reserved": false }, { "reserved": false }]))
        .await
        .unwrap();

    let next = || {
        Database::table(&jobs)
            .select(["id"])
            .filter(col("reserved").eq(false))
            .order_by("id")
            .limit(1)
            .skip_locked()
    };
    let one = Database::start_transaction().await.unwrap();
    let two = Database::start_transaction().await.unwrap();
    let first = one
        .table(&jobs)
        .filter(col("id").eq(next()))
        .update(json!({ "reserved": true }))
        .await
        .unwrap();
    let second = two
        .table(&jobs)
        .filter(col("id").eq(next()))
        .update(json!({ "reserved": true }))
        .await
        .unwrap();

    one.commit().await.unwrap();
    two.commit().await.unwrap();

    let refused = Database::table(&jobs)
        .skip_locked()
        .update(json!({ "reserved": true }))
        .await
        .unwrap_err();

    assert_eq!(ids(&first), [1]);
    assert_eq!(ids(&second), [2]);
    assert!(matches!(refused, DatabaseError::InvalidSql { .. }));
    common::drop(&jobs).await;
}

#[tokio::test]
async fn named_locks_of_the_same_key_run_one_after_the_other() {
    setup();

    let key = unique();
    let events = Arc::new(Mutex::new(Vec::new()));
    let (is_held, release, first) = holder(&key);

    is_held.await.unwrap();
    events.lock().unwrap().push("first:start");

    let second = tokio::spawn({
        let key = key.clone();
        let events = events.clone();

        async move {
            Database::lock(key, move || async move {
                events.lock().unwrap().push("second:start");
                Ok::<(), DatabaseError>(())
            })
            .await
        }
    });

    // The second waits in the queue of this process, without a connection.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(lock_state(&key).await, (1, 0));
    events.lock().unwrap().push("first:end");
    release.send(()).unwrap();
    first.await.unwrap();
    second.await.unwrap().unwrap();

    assert_eq!(
        *events.lock().unwrap(),
        ["first:start", "first:end", "second:start"]
    );
    assert_eq!(lock_state(&key).await, (0, 0));
}

#[tokio::test]
async fn a_named_lock_returns_the_result_of_the_function() {
    setup();

    let result = Database::lock(unique(), async || {
        Ok::<_, DatabaseError>(json!({ "id": 1 }))
    })
    .await
    .unwrap();
    let other = Database::connection("postgres")
        .unwrap()
        .lock(unique(), async || Ok::<_, DatabaseError>("done"))
        .await
        .unwrap();

    assert_eq!(result, json!({ "id": 1 }));
    assert_eq!(other, "done");
}

#[tokio::test]
async fn a_failure_of_the_function_ends_the_lock_and_keeps_its_writes() {
    let table = users().await;
    let key = unique();

    let error = Database::lock(&key, async || {
        Database::table(&table)
            .create(json!({ "name": "Rui" }))
            .await?;

        Err::<(), _>(DatabaseError::InvalidSql {
            reason: "boom".into(),
        })
    })
    .await
    .unwrap_err();
    let acquired = Database::lock(&key, async || Ok::<_, DatabaseError>("acquired"))
        .timeout(Duration::from_secs(1))
        .await
        .unwrap();
    let names: Vec<String> = Database::table(&table)
        .order_by("id")
        .pluck_many("name")
        .await
        .unwrap();

    assert!(error.to_string().contains("boom"));
    assert_eq!(acquired, "acquired");
    // The function runs outside the transaction of the lock, as in Node.
    assert_eq!(names, ["Ana", "Lima", "Rui"]);
    common::drop(&table).await;
}

/// The connection `other`, to the same database: its tasks wait for a lock of `postgres`
/// in the database, as a task of another process.
fn other(connection: ConnectionConfig) -> Connection {
    other_at(connection, URL)
}

fn other_at(connection: ConnectionConfig, url: &str) -> Connection {
    Config::set("database.connections.other", connection.url(url.into())).unwrap();
    Database::connection("other").unwrap()
}

#[tokio::test]
async fn a_named_lock_held_longer_than_the_timeout_fails_with_its_name() {
    setup();

    let key = unique();
    let other = other(ConnectionConfig::postgres());
    let (is_held, release, holder) = holder(&key);

    is_held.await.unwrap();
    // A first connection of the pool takes longer than the timeout.
    other.raw("SELECT 1").execute().await.unwrap();

    // In the queue of this process, and in the database, as another process.
    for connection in [Database::connection("postgres").unwrap(), other.clone()] {
        let started = Instant::now();
        let waited = connection
            .lock(&key, async || Ok::<(), DatabaseError>(()))
            .timeout(Duration::from_millis(100))
            .await
            .unwrap_err();
        let elapsed = started.elapsed();
        let at_once = connection
            .lock(&key, async || Ok::<(), DatabaseError>(()))
            .timeout(Duration::ZERO)
            .await
            .unwrap_err();

        assert!(matches!(&waited, DatabaseError::LockTimeout { name } if *name == key));
        // Not a slice of the wait in the database, which is longer.
        assert!(
            elapsed >= Duration::from_millis(100) && elapsed < Duration::from_millis(800),
            "{elapsed:?}"
        );
        assert!(matches!(at_once, DatabaseError::LockTimeout { .. }));
    }

    release.send(()).unwrap();
    holder.await.unwrap();

    let free = other
        .lock(&key, async || Ok::<_, DatabaseError>(7))
        .timeout(Duration::ZERO)
        .await
        .unwrap();

    assert_eq!(free, 7);
    assert_eq!(lock_state(&key).await, (0, 0));
}

#[tokio::test]
async fn the_tasks_of_a_process_wait_for_a_name_in_a_queue_without_a_connection() {
    // Three connections: the holder, its function and the test, none for the waiters. A
    // busy machine may take a while to open each one.
    setup_with(
        ConnectionConfig::postgres()
            .pool(0, 3)
            .acquire_timeout(Duration::from_secs(10)),
    );

    let key = unique();
    let (held, is_held) = oneshot::channel();
    let (release, released) = oneshot::channel::<()>();
    let holder = tokio::spawn({
        let key = key.clone();

        async move {
            Database::lock(key, move || async move {
                held.send(()).unwrap();
                released.await.unwrap();
                // The queue left a connection for the queries of the function.
                Database::raw("SELECT 1").execute().await
            })
            .await
        }
    });

    is_held.await.unwrap();

    let waiters: Vec<_> = (0..5)
        .map(|_| {
            let key = key.clone();

            tokio::spawn(async move {
                Database::lock(key, async || Database::raw("SELECT 1").execute().await).await
            })
        })
        .collect();

    // They wait in the queue of this process, none in the database.
    tokio::time::sleep(Duration::from_millis(100)).await;

    assert_eq!(lock_state(&key).await, (1, 0));

    release.send(()).unwrap();
    holder.await.unwrap().unwrap();

    for waiter in waiters {
        waiter.await.unwrap().unwrap();
    }

    assert_eq!(lock_state(&key).await, (0, 0));
}

#[tokio::test]
async fn a_timeout_too_long_for_the_clock_waits_as_without_one() {
    setup();

    let key = unique();
    let answer = Database::lock(&key, async || Ok::<_, DatabaseError>(7))
        .timeout(Duration::MAX)
        .await
        .unwrap();

    assert_eq!(answer, 7);
}

#[tokio::test]
async fn a_dropped_lock_ends_with_its_future() {
    setup();

    let key = unique();
    let (held, is_held) = oneshot::channel();
    let task = tokio::spawn({
        let key = key.clone();

        async move {
            Database::lock(key, move || async move {
                held.send(()).unwrap();
                std::future::pending::<()>().await;
                Ok::<(), DatabaseError>(())
            })
            .await
        }
    });

    is_held.await.unwrap();
    task.abort();

    let acquired = Database::lock(&key, async || Ok::<_, DatabaseError>(true))
        .timeout(Duration::from_secs(5))
        .await
        .unwrap();

    assert!(acquired);
}

#[tokio::test]
async fn the_statement_timeout_of_the_connection_never_cuts_the_wait() {
    setup();

    let key = unique();
    // Shorter than a slice of the wait, and long enough for a busy machine.
    let other = other(ConnectionConfig::postgres().statement_timeout(Duration::from_millis(600)));
    let (is_held, release, holder) = holder(&key);

    is_held.await.unwrap();

    let waiter = tokio::spawn({
        let key = key.clone();

        async move {
            other
                .lock(key, async || Ok::<_, DatabaseError>("waited"))
                .await
        }
    });

    until(&key, 1, 1).await;
    // Longer than the `statement_timeout`, which would have ended the wait, and than a
    // slice of the wait, after which it waits again.
    tokio::time::sleep(Duration::from_millis(1_500)).await;

    assert!(!waiter.is_finished());

    release.send(()).unwrap();
    holder.await.unwrap();

    assert_eq!(waiter.await.unwrap().unwrap(), "waited");
}

#[tokio::test]
async fn a_named_lock_inside_a_transaction_holds_a_connection_of_its_own() {
    let table = users().await;
    let key = unique();

    let inside = Database::transaction(async || {
        Database::lock(&key, async || {
            Database::table(&table)
                .create(json!({ "name": "Rui" }))
                .await?;

            // The lock is of another connection: the transaction never holds it.
            let mine: i64 = Database::raw(
                "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND pid = pg_backend_pid()",
            )
            .scalar()
            .await?;

            Ok::<_, DatabaseError>(mine)
        })
        .await
    })
    .await
    .unwrap();

    assert_eq!(inside, 0);
    assert_eq!(Database::table(&table).count().await.unwrap(), 3);
    assert_eq!(lock_state(&key).await, (0, 0));
    common::drop(&table).await;
}

#[tokio::test]
async fn a_lock_lost_at_the_end_of_the_function_still_returns_its_result() {
    setup();

    let key = unique();
    let result = Database::lock(&key, async || {
        // The connection of the lock dies: its end fails, but the function is done.
        Database::raw(
            "SELECT pg_terminate_backend(pid, 5000) FROM pg_locks WHERE locktype = 'advisory' \
             AND granted AND objsubid = 1 \
             AND ((classid::int8 << 32) | objid::int8) = hashtextextended(?, 0)",
        )
        .bind(key.clone())
        .execute()
        .await?;

        Ok::<_, DatabaseError>(7)
    })
    .await
    .unwrap();

    assert_eq!(result, 7);
    until(&key, 0, 0).await;
}

#[tokio::test]
async fn a_task_that_stops_waiting_gives_its_connection_back_within_a_second() {
    setup();

    let key = unique();
    // One connection, which the wait takes.
    let other = other(
        ConnectionConfig::postgres()
            .pool(0, 1)
            .acquire_timeout(Duration::from_secs(5)),
    );
    let (is_held, release, holder) = holder(&key);

    is_held.await.unwrap();

    let waiter = tokio::spawn({
        let key = key.clone();
        let other = other.clone();

        async move { other.lock(key, async || Ok::<_, DatabaseError>(())).await }
    });

    until(&key, 1, 1).await;
    waiter.abort();

    let started = Instant::now();

    // The connection is back in the pool while the lock is still held.
    other.raw("SELECT 1").execute().await.unwrap();

    let back = started.elapsed();

    assert_eq!(lock_state(&key).await, (1, 0));

    release.send(()).unwrap();
    holder.await.unwrap();

    assert!(back < Duration::from_secs(3), "{back:?}");
}

#[tokio::test]
async fn a_lock_outlives_the_timeouts_of_the_transactions_of_its_connection() {
    setup();

    let key = unique();
    // Each one would end the transaction of the lock after 300 ms.
    let url = format!(
        "{URL}?options=-c%20idle_in_transaction_session_timeout%3D300\
         %20-c%20transaction_timeout%3D300%20-c%20statement_timeout%3D300"
    );
    let other = other_at(ConnectionConfig::postgres(), &url);
    let state = other
        .lock(&key, async || {
            tokio::time::sleep(Duration::from_millis(700)).await;

            Ok::<_, DatabaseError>(lock_state(&key).await)
        })
        .await
        .unwrap();
    let applied = other
        .raw("SELECT current_setting('transaction_timeout')")
        .scalar::<String>()
        .await
        .unwrap();

    assert_eq!(applied, "300ms");
    assert_eq!(state, (1, 0));
    assert_eq!(lock_state(&key).await, (0, 0));
}
