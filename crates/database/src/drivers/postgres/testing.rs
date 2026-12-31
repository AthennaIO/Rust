//! The databases of the tests on PostgreSQL: the locks that keep a copy from reading the
//! database of `.env.test` while a test is inside it, and the copies of `database = copy`.

use sqlx::{AssertSqlSafe, Connection as _, PgConnection};
use tokio::sync::Mutex;

use super::{PostgresDriver, query_error};
use crate::DatabaseError;

/// How many copies of one database may exist at once, one for each test process.
const SLOTS: i32 = 256;

/// A connection to the database `postgres` of a server, for the advisory locks of the
/// tests: a lock belongs to a database, and the database of `.env.test` is copied while
/// nobody is in it. It stays open until the process ends, which frees its locks.
struct Locks {
    server: String,
    connection: PgConnection,
    /// The databases whose shared lock this process holds.
    shared: Vec<String>,
}

static LOCKS: Mutex<Vec<Locks>> = Mutex::const_new(Vec::new());

/// A name of PostgreSQL between quotes.
fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

impl PostgresDriver {
    /// The database of the connection, the one of `.env.test`.
    fn source(&self) -> String {
        self.options
            .get_database()
            .unwrap_or(self.options.get_username())
            .to_string()
    }

    /// The server and the database of the connection: two connections with the same one
    /// share a copy.
    pub(crate) fn source_key(&self) -> String {
        format!(
            "{}:{}/{}",
            self.options.get_host(),
            self.options.get_port(),
            self.source()
        )
    }

    /// The connection of the locks of this server, opened once.
    async fn locks<'a>(&self, all: &'a mut Vec<Locks>) -> Result<&'a mut Locks, DatabaseError> {
        let server = format!("{}:{}", self.options.get_host(), self.options.get_port());

        if let Some(index) = all.iter().position(|locks| locks.server == server) {
            return Ok(&mut all[index]);
        }

        let mut connection = PgConnection::connect_with(&self.options.clone().database("postgres"))
            .await
            .map_err(|error| DatabaseError::NotConnected {
                connection: self.connection.clone(),
                reason: format!(
                    "the tests keep their locks in the database `postgres` of the server, \
                     which did not answer: {}",
                    query_error(&self.connection, error)
                ),
            })?;

        // A lock waits for as long as the tests that hold it.
        sqlx::raw_sql("SET statement_timeout = 0")
            .execute(&mut connection)
            .await
            .map_err(|error| query_error(&self.connection, error))?;
        all.push(Locks {
            server,
            connection,
            shared: Vec::new(),
        });

        let last = all.len() - 1;

        Ok(&mut all[last])
    }

    /// Hold the database of `.env.test` while the transaction of the test is in it, so a
    /// copy waits for the test to end. Without the database `postgres`, nothing waits, and a
    /// copy fails when it finds the test inside.
    pub(crate) async fn hold_source(&self) -> Result<(), DatabaseError> {
        let source = self.source();
        let mut all = LOCKS.lock().await;
        let Ok(locks) = self.locks(&mut all).await else {
            return Ok(());
        };

        if locks.shared.contains(&source) {
            return Ok(());
        }

        sqlx::query("SELECT pg_advisory_lock_shared(hashtext($1), 0)")
            .bind(format!("athenna:source:{source}"))
            .execute(&mut locks.connection)
            .await
            .map_err(|error| query_error(&self.connection, error))?;
        locks.shared.push(source);
        Ok(())
    }

    /// Copy the database of `.env.test` into a free slot, as `app_test_3`, and return its
    /// name. The slot stays with this process until it ends; the next process that takes it
    /// drops what is there.
    pub(crate) async fn copy_for_test(&self) -> Result<String, DatabaseError> {
        let source = self.source();
        let mut all = LOCKS.lock().await;
        let locks = self.locks(&mut all).await?;
        let error = |error| query_error(&self.connection, error);
        let mut slot = None;

        for number in 1..=SLOTS {
            let taken: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext($1), $2)")
                .bind(format!("athenna:slot:{source}"))
                .bind(number)
                .fetch_one(&mut locks.connection)
                .await
                .map_err(error)?;

            if taken {
                slot = Some(number);
                break;
            }
        }

        let number = slot.ok_or_else(|| DatabaseError::NotConnected {
            connection: self.connection.clone(),
            reason: format!("the {SLOTS} copies of \"{source}\" are all in use"),
        })?;
        let copy = format!("{source}_test_{number}");
        let key = format!("athenna:source:{source}");

        // Nobody may be in the database while it is copied: the tests that are inside hold
        // it shared, and the copy waits for them.
        sqlx::query("SELECT pg_advisory_lock(hashtext($1), 0)")
            .bind(&key)
            .execute(&mut locks.connection)
            .await
            .map_err(error)?;

        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", quote(&copy));
        let create = format!(
            "CREATE DATABASE {} TEMPLATE {}",
            quote(&copy),
            quote(&source)
        );
        let mut copied = sqlx::raw_sql(AssertSqlSafe(drop))
            .execute(&mut locks.connection)
            .await;

        if copied.is_ok() {
            copied = sqlx::raw_sql(AssertSqlSafe(create))
                .execute(&mut locks.connection)
                .await;
        }

        let _ = sqlx::query("SELECT pg_advisory_unlock(hashtext($1), 0)")
            .bind(&key)
            .execute(&mut locks.connection)
            .await;

        match copied.map_err(error) {
            Ok(_) => Ok(copy),
            Err(DatabaseError::Query {
                code: Some(code), ..
            }) if code == "55006" => Err(DatabaseError::Query {
                code: Some(code),
                message: format!(
                    "another connection is in \"{source}\", which a copy needs empty: close \
                     the SQL editors open in it, and run the tests with `cargo nextest`, where \
                     each test has a process of its own"
                ),
            }),
            Err(error) => Err(error),
        }
    }
}
