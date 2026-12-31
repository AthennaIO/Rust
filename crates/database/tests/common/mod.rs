//! What the tests of PostgreSQL share. They run against the PostgreSQL of the tests in the
//! port 25432, which `cargo xtask check` starts with Docker when none answers there. Each
//! test creates tables with names of its own, so they run at the same time.

#![allow(dead_code, clippy::unwrap_used)]

use athenna_common::Uuid;
use athenna_config::Config;
use athenna_database::prelude::*;

pub const URL: &str = "postgres://athenna:athenna@127.0.0.1:25432/athenna";

/// The connection `postgres` pointing to the PostgreSQL of the tests.
pub fn setup() {
    setup_with(ConnectionConfig::postgres());
}

/// The connection `postgres` with these options, pointing to the PostgreSQL of the tests.
pub fn setup_with(connection: ConnectionConfig) {
    Config::set("database.connections.postgres", connection.url(URL.into())).unwrap();
}

/// A name of a table that no other test uses.
pub fn unique() -> String {
    format!("t_{}", Uuid::new_v4().simple())
}

/// Create a table with the columns, as `id serial PRIMARY KEY, name text`, and return its
/// name.
pub async fn table(columns: &str) -> String {
    let name = unique();

    Database::raw(RawSql::unchecked(format!(
        "CREATE TABLE {name} ({columns})"
    )))
    .execute()
    .await
    .unwrap();
    name
}

/// Drop the table.
pub async fn drop(table: &str) {
    Database::drop_table(table).await.unwrap();
}
