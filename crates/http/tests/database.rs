//! The reads of a request stay on the primary database after it writes.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use athenna_config::prelude::*;
use athenna_database::{
    ConnectionConfig, Database, DatabaseError, Driver, DriverFactory, NoTransactions, Record,
    Statement,
};
use athenna_http::prelude::*;

/// Who answered each query: the primary or a replica.
static ANSWERS: Mutex<Vec<&str>> = Mutex::new(Vec::new());

/// A driver that keeps who answered, without a database.
struct Answers;

impl Driver for Answers {
    type Session = NoTransactions;

    async fn fetch(&self, _: Statement) -> Result<Vec<Record>, DatabaseError> {
        ANSWERS.lock().unwrap().push("primary");
        Ok(Vec::new())
    }

    async fn execute(&self, _: Statement) -> Result<u64, DatabaseError> {
        ANSWERS.lock().unwrap().push("primary");
        Ok(1)
    }

    async fn read(&self, _: Statement) -> Result<Vec<Record>, DatabaseError> {
        ANSWERS.lock().unwrap().push("replica");
        Ok(Vec::new())
    }
}

#[tokio::test]
async fn after_a_write_the_reads_of_the_request_stay_on_the_primary() {
    DriverFactory::create_driver("answers", |_, _| Ok(Answers));
    Config::set("database.default", "answers").unwrap();
    Config::set(
        "database.connections.answers",
        ConnectionConfig::new("answers").read(["replica.example.com"]),
    )
    .unwrap();

    Route::post("/orders", async |ctx: Context| {
        Database::raw("SELECT * FROM orders").fetch_all().await?;
        Database::raw("INSERT INTO orders (item) VALUES (?)")
            .bind("book")
            .execute()
            .await?;
        Database::raw("SELECT * FROM orders").fetch_all().await?;

        ctx.response.status(201).send("ok")
    });

    TestRequest::new()
        .post("/orders")
        .await
        .assert_status_code(201);
    TestRequest::new()
        .post("/orders")
        .await
        .assert_status_code(201);

    assert_eq!(
        *ANSWERS.lock().unwrap(),
        [
            "replica", "primary", "primary", "replica", "primary", "primary"
        ]
    );
}
