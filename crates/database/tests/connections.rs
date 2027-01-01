//! The connections, the drivers and the provider, with a driver of the project: no database
//! needed.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use athenna_common::Exception;
use athenna_config::Config;
use athenna_database::prelude::*;
use athenna_database::{
    DatabaseProvider, Driver, DriverFactory, NoTransactions, Record, Statement,
};
use athenna_ioc::prelude::Provider;

/// The connections whose driver is open.
static OPEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// How many drivers the factory built.
static BUILT: AtomicUsize = AtomicUsize::new(0);

/// A driver of the project, which answers each query with the SQL it received.
struct Answers {
    connection: String,
}

impl Driver for Answers {
    type Session = NoTransactions;

    async fn connect(&self) -> Result<(), DatabaseError> {
        OPEN.lock().unwrap().push(self.connection.clone());
        Ok(())
    }

    fn is_connected(&self) -> bool {
        OPEN.lock().unwrap().contains(&self.connection)
    }

    async fn close(&self) -> Result<(), DatabaseError> {
        OPEN.lock().unwrap().retain(|name| *name != self.connection);
        Ok(())
    }

    async fn fetch(&self, statement: Statement) -> Result<Vec<Record>, DatabaseError> {
        let mut record = Record::new();

        record.insert("sql", statement.sql());
        Ok(vec![record])
    }

    async fn execute(&self, _: Statement) -> Result<u64, DatabaseError> {
        Ok(7)
    }
}

/// The connections `answers`, the default, and `reports`, both of the driver `answers`.
fn setup() {
    DriverFactory::create_driver("answers", |connection, _| {
        BUILT.fetch_add(1, Ordering::SeqCst);

        Ok(Answers {
            connection: connection.into(),
        })
    });
    Config::set("database.default", "answers").unwrap();
    Config::set(
        "database.connections",
        DatabaseConfig::connections([
            ("answers", ConnectionConfig::new("answers")),
            ("reports", ConnectionConfig::new("answers")),
        ]),
    )
    .unwrap();
}

#[test]
fn the_drivers_and_the_connections_are_listed() {
    setup();

    assert!(DriverFactory::available_drivers().contains(&"answers".to_string()));
    assert_eq!(
        DriverFactory::available_connections(),
        ["answers", "reports"]
    );
}

#[tokio::test]
async fn a_driver_of_the_project_answers_the_queries_of_database() {
    setup();

    let record = Database::raw("SELECT 1").fetch_one().await.unwrap();
    let changed = Database::connection("reports")
        .unwrap()
        .raw("DELETE FROM orders")
        .execute()
        .await
        .unwrap();

    assert_eq!(record.get::<String>("sql").unwrap(), "SELECT 1");
    assert_eq!(changed, 7);
    assert_eq!(Database::connection("reports").unwrap().name(), "reports");
    assert!(
        Database::connection("reports")
            .unwrap()
            .driver::<Answers>()
            .is_some()
    );
}

#[test]
fn a_connection_that_is_not_configured_fails() {
    setup();

    let error = Database::connection("analytics").unwrap_err();

    assert_eq!(
        Exception::from(error).code,
        "E_NOT_IMPLEMENTED_CONFIG_ERROR"
    );
}

#[test]
fn a_driver_that_does_not_exist_fails() {
    setup();
    Config::set(
        "database.connections.legacy",
        ConnectionConfig::new("oracle"),
    )
    .unwrap();

    let error = Database::connection("legacy").unwrap_err();

    assert_eq!(Exception::from(error).code, "E_NOT_FOUND_DRIVER_ERROR");
}

#[tokio::test]
async fn connect_close_and_close_all_reach_the_drivers() {
    setup();

    let reports = Database::connection("reports").unwrap();

    assert!(!Database::is_connected());

    Database::connect().await.unwrap();
    reports.connect().await.unwrap();
    assert!(Database::is_connected());

    Database::close().await.unwrap();
    assert!(!Database::is_connected());
    assert!(reports.is_connected());

    Database::close_all().await.unwrap();
    assert!(!reports.is_connected());
}

#[tokio::test]
async fn the_provider_checks_the_connections_and_closes_them_on_shutdown() {
    setup();

    DatabaseProvider.register().await.unwrap();
    Database::connect().await.unwrap();

    DatabaseProvider.shutdown().await.unwrap();
    assert!(!Database::is_connected());

    Config::set("database.default", "analytics").unwrap();

    assert!(DatabaseProvider.register().await.is_err());
}

#[tokio::test]
async fn the_shutdown_opens_no_connection_that_was_never_used() {
    setup();

    DatabaseProvider.shutdown().await.unwrap();

    assert_eq!(BUILT.load(Ordering::SeqCst), 0);

    // The register builds each driver to check it, without connecting.
    DatabaseProvider.register().await.unwrap();
    DatabaseProvider.shutdown().await.unwrap();

    assert!(OPEN.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_table_starts_a_query_of_its_connection() {
    setup();

    let default = Database::table("users")
        .filter(col("id").eq(7))
        .find_or_fail()
        .await
        .unwrap();
    let reports = Database::connection("reports")
        .unwrap()
        .table("orders")
        .find_many()
        .await
        .unwrap();

    // Each driver numbers the `?` as its database writes them.
    assert_eq!(
        default.get::<String>("sql").unwrap(),
        r#"SELECT * FROM "users" WHERE "id" = ? LIMIT ?"#
    );
    assert_eq!(
        reports[0].get::<String>("sql").unwrap(),
        r#"SELECT * FROM "orders""#
    );
}

#[tokio::test]
async fn a_driver_without_named_locks_refuses_them() {
    setup();

    let error = Database::lock("reports", async || Ok::<_, DatabaseError>(1))
        .await
        .unwrap_err();

    assert!(
        matches!(&error, DatabaseError::NotSupported { driver, method: "lock" } if driver == "answers"),
        "{error:?}"
    );
}
