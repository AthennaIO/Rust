//! What the driver `postgres` tells about its queries, and the replicas that answer the
//! reads.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used)]

mod common;

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use athenna_database::prelude::*;
use athenna_database::{QueryExecuted, Raw};
use common::{setup, setup_with, table};
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context, SubscriberExt};

/// The events of `tracing` of Athenna, each as `LEVEL message key=value ..`.
#[derive(Clone, Default)]
struct Events(Arc<Mutex<Vec<String>>>);

impl Events {
    /// Keep the events of this thread, as a `#[tokio::test]` runs on one.
    fn capture() -> (Self, tracing::subscriber::DefaultGuard) {
        let events = Self::default();
        let guard =
            tracing::subscriber::set_default(tracing_subscriber::registry().with(events.clone()));

        (events, guard)
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = write!(self.0, " {}={value:?}", field.name());
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Events {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        // sqlx writes events of its own.
        if event.metadata().target() != "athenna_database" {
            return;
        }

        let mut line = Line(event.metadata().level().to_string());

        event.record(&mut line);
        self.0.lock().unwrap().push(line.0);
    }
}

/// Which pool answered: the replicas call themselves `athenna-read`.
async fn answered() -> String {
    Database::raw("SELECT current_setting('application_name')")
        .scalar()
        .await
        .unwrap()
}

fn insert(table: &str) -> Raw {
    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (name) VALUES (?)"
    )))
    .bind("Ana")
}

#[tokio::test]
async fn a_listener_receives_the_sql_the_time_and_the_place_without_the_values() {
    setup();

    let queries: Arc<Mutex<Vec<QueryExecuted>>> = Arc::default();
    let kept = queries.clone();

    Database::listen(move |query: &QueryExecuted| kept.lock().unwrap().push(query.clone()));

    let line = line!() + 1;
    Database::raw("SELECT ?::text")
        .bind("secret-value")
        .execute()
        .await
        .unwrap();
    let _ = Database::raw("SELEC 1").execute().await;

    let queries = queries.lock().unwrap().clone();

    assert_eq!(queries.len(), 2);
    assert_eq!(queries[0].sql, "SELECT ?::text");
    assert_eq!(queries[0].connection, "postgres");
    assert!(!queries[0].failed);
    assert!(queries[1].failed);

    let place = queries[0].place.unwrap();

    assert!(place.file().ends_with("observe.rs"), "{place}");
    assert_eq!(place.line(), line);
    assert!(!format!("{queries:?}").contains("secret-value"));
}

#[cfg(feature = "testing")]
#[tokio::test]
async fn assert_query_count_counts_since_the_last_check() {
    setup();

    Database::raw("SELECT 1").execute().await.unwrap();
    Database::raw("SELECT 2").execute().await.unwrap();
    Database::assert_query_count(2);
    Database::assert_query_count(0);
}

#[tokio::test]
async fn reads_go_to_a_replica_and_writes_to_the_primary() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    let table = table("name text").await;

    assert_eq!(answered().await, "athenna-read");

    // Outside a request, nothing sticks.
    insert(&table).execute().await.unwrap();
    assert_eq!(answered().await, "athenna-read");

    let locked = Database::raw(RawSql::unchecked(format!(
        "SELECT current_setting('application_name') AS name FROM {table} FOR UPDATE"
    )))
    .fetch_one()
    .await
    .unwrap();
    let inside: String = Database::transaction(async || answered_now().await)
        .await
        .unwrap();

    assert_eq!(locked.get::<String>("name").unwrap(), "athenna");
    assert_eq!(inside, "athenna");

    common::drop(&table).await;
}

async fn answered_now() -> Result<String, DatabaseError> {
    Database::raw("SELECT current_setting('application_name')")
        .scalar()
        .await
}

#[tokio::test]
async fn after_a_write_the_reads_of_a_request_stay_on_the_primary() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    let table = table("name text").await;

    athenna_database::__private::sticky(async {
        assert_eq!(answered().await, "athenna-read");

        insert(&table).execute().await.unwrap();

        assert_eq!(answered().await, "athenna");
    })
    .await;

    // A new request starts on the replica.
    athenna_database::__private::sticky(async {
        assert_eq!(answered().await, "athenna-read");
    })
    .await;

    common::drop(&table).await;
}

#[tokio::test]
async fn without_sticky_the_reads_go_to_a_replica_even_after_a_write() {
    setup_with(
        ConnectionConfig::postgres()
            .read(["localhost:25432"])
            .sticky(false),
    );

    let table = table("name text").await;

    athenna_database::__private::sticky(async {
        insert(&table).execute().await.unwrap();

        assert_eq!(answered().await, "athenna-read");
    })
    .await;

    common::drop(&table).await;
}

#[tokio::test]
async fn a_replica_needs_a_host_and_a_numeric_port() {
    setup_with(ConnectionConfig::postgres().read(["localhost:port"]));

    let error = Database::raw("SELECT 1").execute().await.unwrap_err();

    assert!(
        matches!(error, DatabaseError::InvalidOption { option: "read", .. }),
        "{error:?}"
    );
}

#[tokio::test]
async fn db_debug_logs_each_query_with_its_time_and_place_never_its_values() {
    setup_with(ConnectionConfig::postgres().debug(true));

    let (events, _guard) = Events::capture();
    let line = line!() + 1;
    Database::raw("SELECT ?::text")
        .bind("secret-value")
        .execute()
        .await
        .unwrap();

    let events = events.take();

    assert_eq!(events.len(), 1, "{events:?}");
    assert!(events[0].starts_with("INFO message=Query"), "{events:?}");
    assert!(events[0].contains("sql=SELECT ?::text"), "{events:?}");
    assert!(
        events[0].contains(&format!("observe.rs:{line}:")),
        "{events:?}"
    );
    assert!(events[0].contains("time_ms="), "{events:?}");
    assert!(!events[0].contains("secret-value"), "{events:?}");
}

#[tokio::test]
async fn a_slow_query_is_a_warning_with_its_place() {
    // A wide margin: with every test at once, even `SELECT 1` may wait a few hundred ms.
    setup_with(ConnectionConfig::postgres().slow_query(Duration::from_millis(1_500)));

    // The time of a query includes the wait for its connection, as the first one opens.
    Database::raw("SELECT 1").execute().await.unwrap();

    let (events, _guard) = Events::capture();

    Database::raw("SELECT 1").execute().await.unwrap();
    let quick = events.take();
    assert!(quick.is_empty(), "{quick:?}");

    let line = line!() + 1;
    Database::raw("SELECT pg_sleep(1.6)")
        .execute()
        .await
        .unwrap();

    let events = events.take();

    assert_eq!(events.len(), 1, "{events:?}");
    assert!(
        events[0].starts_with("WARN message=Slow query"),
        "{events:?}"
    );
    assert!(
        events[0].contains(&format!("observe.rs:{line}:")),
        "{events:?}"
    );
}

#[tokio::test]
async fn a_replica_that_does_not_connect_sends_the_reads_to_the_primary() {
    setup_with(
        ConnectionConfig::postgres()
            .read(["127.0.0.1:1"])
            .acquire_timeout(Duration::from_millis(1500)),
    );

    let (events, _guard) = Events::capture();

    assert_eq!(answered().await, "athenna");
    assert!(events.take()[0].contains("A replica did not connect"));

    // It is skipped now, without waiting for it: a busy machine may take a while, never
    // the 1.5 s of the replica.
    let started = Instant::now();

    assert_eq!(answered().await, "athenna");
    assert!(started.elapsed() < Duration::from_millis(1000));
    assert!(events.take().is_empty());
}

#[tokio::test]
async fn the_helpers_of_the_schema_read_from_the_primary() {
    // A busy machine may take a while to open the first connection of the primary.
    setup_with(
        ConnectionConfig::postgres()
            .read(["127.0.0.1:1"])
            .acquire_timeout(Duration::from_millis(1500)),
    );

    let table = table("name text").await;
    let (events, _guard) = Events::capture();

    assert!(Database::has_table(&table).await.unwrap());
    assert!(Database::get_tables().await.unwrap().contains(&table));
    assert!(events.take().is_empty());

    common::drop(&table).await;
}

#[tokio::test]
async fn after_a_transaction_the_reads_of_a_request_stay_on_the_primary() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    let table = table("name text").await;

    athenna_database::__private::sticky(async {
        Database::transaction(async || insert(&table).execute().await)
            .await
            .unwrap();

        assert_eq!(answered().await, "athenna");
    })
    .await;

    athenna_database::__private::sticky(async {
        let trx = Database::start_transaction().await.unwrap();

        trx.raw(RawSql::unchecked(format!(
            "INSERT INTO {table} (name) VALUES (?)"
        )))
        .bind("Lima")
        .execute()
        .await
        .unwrap();
        trx.commit().await.unwrap();

        assert_eq!(answered().await, "athenna");
    })
    .await;

    common::drop(&table).await;
}

#[tokio::test]
async fn production_warns_about_a_remote_connection_without_tls() {
    athenna_config::Env::set("APP_ENV", "production");

    let (events, _guard) = Events::capture();
    let driver = |url: &str| {
        athenna_database::PostgresDriver::new(
            "postgres",
            &ConnectionConfig::postgres().url(url.into()),
        )
        .unwrap()
    };

    driver("postgres://ana:secret@db.example.com/orders");

    let warned = events.take();

    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("without TLS"), "{warned:?}");
    assert!(!warned[0].contains("secret"), "{warned:?}");

    driver("postgres://ana:secret@db.example.com/orders?sslmode=require");
    driver("postgres://ana:secret@localhost/orders");
    driver("postgres://ana:secret@127.0.0.1/orders");

    assert!(events.take().is_empty());

    athenna_config::Env::set("APP_ENV", "local");
    driver("postgres://ana:secret@db.example.com/orders");

    assert!(events.take().is_empty());
}

#[tokio::test]
async fn a_query_of_a_table_reads_from_a_replica_unless_it_asks_for_the_primary() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    let answered = async |query: QueryBuilder| -> String {
        query
            .from_raw("(SELECT current_setting('application_name') AS name) AS settings")
            .pluck("name")
            .await
            .unwrap()
            .unwrap()
    };

    athenna_database::__private::sticky(async {
        assert_eq!(answered(Database::table("settings")).await, "athenna-read");
        assert_eq!(
            answered(Database::table("settings").use_write_connection()).await,
            "athenna"
        );
        assert_eq!(answered(Database::table("settings")).await, "athenna-read");
    })
    .await;
}

#[tokio::test]
async fn a_word_of_sql_inside_a_string_still_reads_from_a_replica() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    let answered = async |query: QueryBuilder| -> String {
        query
            .from_raw(
                "(SELECT current_setting('application_name') AS name, '{}'::jsonb AS meta) AS settings",
            )
            .pluck("name")
            .await
            .unwrap()
            .unwrap()
    };

    athenna_database::__private::sticky(async {
        // The keys of a path are a string of the SQL, as `'{"into"}'`.
        let words = Database::table("settings")
            .filter(col("meta->into").is_null())
            .filter(col("meta->for").is_null() | col("meta->update").eq("x"))
            .filter(col("meta->nextval").gt(1) | col("meta->pg_advisory_lock").is_null());

        assert_eq!(answered(words).await, "athenna-read");
        assert_eq!(answered(Database::table("settings")).await, "athenna-read");
    })
    .await;
}

#[tokio::test]
async fn a_write_of_a_table_sticks_to_the_primary() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    let table = table("name text").await;

    athenna_database::__private::sticky(async {
        assert_eq!(answered().await, "athenna-read");

        Database::table(&table)
            .create(serde_json::json!({ "name": "Ana" }))
            .await
            .unwrap();

        assert_eq!(answered().await, "athenna");
    })
    .await;

    athenna_database::__private::sticky(async {
        Database::table(&table)
            .filter(col("name").eq("Ana"))
            .delete()
            .await
            .unwrap();

        assert_eq!(answered().await, "athenna");
    })
    .await;

    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_first_looks_for_the_row_on_the_primary() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    let table = table("id serial PRIMARY KEY, name text UNIQUE").await;
    let view = format!("{table}_answered");

    // The view says which server read the row: a replica may not have it yet.
    Database::raw(RawSql::unchecked(format!(
        "CREATE VIEW {view} AS SELECT id, name, \
         current_setting('application_name') AS answered FROM {table}"
    )))
    .execute()
    .await
    .unwrap();
    insert(&table).execute().await.unwrap();

    let row = Database::table(&view)
        .filter(col("name").eq("Ana"))
        .create_or_first(serde_json::json!({ "name": "Ana" }))
        .await
        .unwrap();

    assert_eq!(row.get::<String>("answered").unwrap(), "athenna");

    Database::raw(RawSql::unchecked(format!("DROP VIEW {view}")))
        .execute()
        .await
        .unwrap();
    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_first_looks_again_on_the_primary_after_the_insert_found_the_row() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    let table = table("id serial PRIMARY KEY, name text UNIQUE").await;
    let view = format!("{table}_answered");

    // The first look misses the row, as a replica behind would; the insert hits its
    // unique index; the second look finds it.
    for sql in [
        format!("CREATE SEQUENCE {view}_looks"),
        format!(
            "CREATE VIEW {view} AS SELECT id, name, \
             current_setting('application_name') AS answered FROM {table} \
             WHERE nextval('{view}_looks') > 1"
        ),
    ] {
        Database::raw(RawSql::unchecked(sql))
            .execute()
            .await
            .unwrap();
    }
    insert(&table).execute().await.unwrap();

    let row = Database::table(&view)
        .filter(col("name").eq("Ana"))
        .create_or_first(serde_json::json!({ "name": "Ana" }))
        .await
        .unwrap();

    assert_eq!(row.get::<String>("answered").unwrap(), "athenna");

    for sql in [
        format!("DROP VIEW {view}"),
        format!("DROP SEQUENCE {view}_looks"),
    ] {
        Database::raw(RawSql::unchecked(sql))
            .execute()
            .await
            .unwrap();
    }
    common::drop(&table).await;
}

#[tokio::test]
async fn create_or_ignore_looks_for_the_row_on_the_primary() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    // No unique index, and a view that shows the rows only to the primary.
    let table = table("id serial PRIMARY KEY, name text").await;
    let view = format!("{table}_primary");

    Database::raw(RawSql::unchecked(format!(
        "CREATE VIEW {view} AS SELECT id, name FROM {table} \
         WHERE current_setting('application_name') = 'athenna'"
    )))
    .execute()
    .await
    .unwrap();
    insert(&table).execute().await.unwrap();

    let created = Database::table(&view)
        .filter(col("name").eq("Ana"))
        .create_or_ignore(serde_json::json!({ "name": "Ana" }))
        .await
        .unwrap();

    assert!(created.is_none());

    Database::raw(RawSql::unchecked(format!("DROP VIEW {view}")))
        .execute()
        .await
        .unwrap();
    common::drop(&table).await;
}

#[tokio::test]
async fn use_write_connection_reads_one_query_from_the_primary_without_sticking() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    let table = table("name text").await;

    athenna_database::__private::sticky(async {
        assert_eq!(answered().await, "athenna-read");

        let forced: String = Database::raw("SELECT current_setting('application_name')")
            .use_write_connection()
            .scalar()
            .await
            .unwrap();

        assert_eq!(forced, "athenna");

        // Reads on the primary change nothing, so the next read goes to a replica again.
        assert!(Database::has_table(&table).await.unwrap());
        assert_eq!(answered().await, "athenna-read");

        insert(&table).execute().await.unwrap();
        assert_eq!(answered().await, "athenna");
    })
    .await;

    // A write that returns its rows sticks too.
    athenna_database::__private::sticky(async {
        Database::raw(RawSql::unchecked(format!(
            "INSERT INTO {table} (name) VALUES ('Lima') RETURNING name"
        )))
        .fetch_one()
        .await
        .unwrap();

        assert_eq!(answered().await, "athenna");
    })
    .await;

    common::drop(&table).await;
}

#[tokio::test]
async fn a_query_that_locks_reads_from_the_primary() {
    setup_with(ConnectionConfig::postgres().read(["localhost:25432"]));

    let table = table("name text").await;
    let answered = async |query: QueryBuilder| -> String {
        query
            .from_raw("(SELECT current_setting('application_name') AS name) AS settings")
            .pluck("name")
            .await
            .unwrap()
            .unwrap()
    };

    athenna_database::__private::sticky(async {
        assert_eq!(answered(Database::table("settings")).await, "athenna-read");
        assert_eq!(
            answered(Database::table("settings").for_share()).await,
            "athenna"
        );
    })
    .await;

    athenna_database::__private::sticky(async {
        let locked = Database::table(&table).select(["name"]).for_share();

        assert_eq!(
            answered(Database::table("settings").filter(!exists(locked))).await,
            "athenna"
        );
    })
    .await;

    common::drop(&table).await;
}
