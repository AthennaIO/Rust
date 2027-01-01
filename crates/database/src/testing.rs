//! The database of a test of `#[athenna::test]`: a transaction of the test process by
//! default, or a copy of its own with `database = copy`.
//!
//! The harness of `athenna-test` says it with `ATHENNA_TEST_DATABASE`, which reaches a
//! command or a server that the test starts in another process. There, in a build without
//! the feature `testing`, the variables may only redirect a connection to its copy, or
//! refuse its queries: they never create nor drop anything.

use athenna_config::env;

use crate::DatabaseError;

/// The variable that says how the test of this process, or of its parent, keeps its
/// database: `transaction` or `copy`.
pub(crate) const MODE: &str = "ATHENNA_TEST_DATABASE";

/// How a connection behaves under a test.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Test {
    /// Its statements go through the transaction of the test process.
    #[cfg_attr(not(feature = "testing"), allow(dead_code))]
    pub(crate) root: bool,
    /// It refuses every statement: the transaction of the test lives in another process.
    pub(crate) refused: bool,
}

/// The name of a lock of `Database::lock()` in the transaction of the test of this
/// process: the tests of other processes share the database, never their locks.
pub(crate) fn lock_name(key: &str) -> String {
    static PROCESS: std::sync::OnceLock<String> = std::sync::OnceLock::new();

    let process = PROCESS.get_or_init(|| uuid::Uuid::new_v4().simple().to_string());

    format!("{process}:{key}")
}

/// The variable with the copy of a connection, as `ATHENNA_TEST_DATABASE_POSTGRES`.
pub(crate) fn variable(connection: &str) -> String {
    let name: String = connection
        .chars()
        .map(|char| match char.is_ascii_alphanumeric() {
            true => char.to_ascii_uppercase(),
            false => '_',
        })
        .collect();

    format!("{MODE}_{name}")
}

/// What the test of the process says about the connection, and the copy it uses in place
/// of its database. Outside `APP_ENV=test`, nothing.
pub(crate) fn of(connection: &str) -> (Test, Option<String>) {
    let environment: String = env("APP_ENV", "");

    if environment != "test" {
        return (Test::default(), None);
    }

    let mode: String = env(MODE, "");

    match mode.as_str() {
        "transaction" if harness() => (
            Test {
                root: true,
                ..Test::default()
            },
            None,
        ),
        "transaction" => (
            Test {
                refused: true,
                ..Test::default()
            },
            None,
        ),
        "copy" => {
            let copy: String = env(&variable(connection), "");

            match copy.is_empty() {
                true => (
                    Test {
                        refused: true,
                        ..Test::default()
                    },
                    None,
                ),
                false => (Test::default(), Some(copy)),
            }
        }
        _ => (Test::default(), None),
    }
}

/// Whether the test runs in this process, with the feature `testing`.
fn harness() -> bool {
    #[cfg(feature = "testing")]
    return athenna_common::__private::harness::running();

    #[cfg(not(feature = "testing"))]
    false
}

/// The error of a connection whose test keeps its database where this process cannot see
/// it.
pub(crate) fn refused(connection: &str) -> DatabaseError {
    DatabaseError::NotConnected {
        connection: connection.into(),
        reason: "the database of the test is a transaction of the process of the test, which \
                 this process cannot see: give the test `#[athenna::test(database = copy)]` \
                 when it starts a command or a server, and turn on the feature `testing` of \
                 `athenna-database` (`test` of `athenna`) in the tests"
            .into(),
    }
}

#[cfg(feature = "testing")]
pub(crate) use root::{copy_databases, forget, root};

#[cfg(feature = "testing")]
mod root {
    use std::sync::{Arc, Mutex, PoisonError};

    use athenna_config::{Config, Env};
    use tokio::runtime::{Handle, Id};
    use tokio::sync::OnceCell;

    use super::MODE;
    use crate::transaction::{Scope, TransactionOptions};
    use crate::{Connection, DatabaseConfig, DatabaseError};

    /// The transaction of the test on a connection, and the runtime of its connection.
    struct Root {
        scope: Scope,
        runtime: Option<Id>,
    }

    type Roots = Vec<(String, Arc<OnceCell<Root>>)>;

    /// The transaction of the test of each connection, opened on its first statement and
    /// never committed: the end of the process rolls it back.
    static ROOTS: Mutex<Roots> = Mutex::new(Vec::new());

    /// The transaction of the test on the connection, opened on its first statement.
    pub(crate) async fn root(connection: &Connection) -> Result<Scope, DatabaseError> {
        let cell = {
            let mut roots = ROOTS.lock().unwrap_or_else(PoisonError::into_inner);

            match roots.iter().find(|(name, _)| name == connection.name()) {
                Some((_, cell)) => cell.clone(),
                None => {
                    let cell = Arc::new(OnceCell::new());

                    roots.push((connection.name().into(), cell.clone()));
                    cell
                }
            }
        };
        let root = cell.get_or_try_init(|| open(connection)).await?;
        let runtime = Handle::try_current().ok().map(|handle| handle.id());

        if root.runtime != runtime {
            return Err(DatabaseError::NotConnected {
                connection: connection.name().into(),
                reason: "the transaction of the test was opened in another runtime of Tokio: \
                         run the setup and the test as one `async fn` of `#[athenna::test]`"
                    .into(),
            });
        }

        Ok(root.scope.clone())
    }

    async fn open(connection: &Connection) -> Result<Root, DatabaseError> {
        // While it is open, a copy of `database = copy` waits for it to end.
        #[cfg(feature = "postgres")]
        if let Some(driver) = connection.driver::<crate::PostgresDriver>() {
            driver.hold_source().await?;
        }

        let session = connection.begin(TransactionOptions::default()).await?;

        Ok(Root {
            scope: Scope::test(connection.name(), session),
            runtime: Handle::try_current().ok().map(|handle| handle.id()),
        })
    }

    /// Roll back the transaction of the test of a connection, or of all of them, before
    /// their pools close: a pool waits for the connection that it holds.
    pub(crate) fn forget(connection: Option<&str>) {
        ROOTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(name, _)| connection.is_some_and(|connection| connection != name));
    }

    /// Copy the database of each connection for the test of this process, and point the
    /// connections to the copies, here and in the processes that the test starts.
    pub(crate) async fn copy_databases() -> Result<(), DatabaseError> {
        let database = Config::get::<DatabaseConfig>();
        // The source of each copy, so two connections to one database share it.
        let mut copies: Vec<(String, String)> = Vec::new();
        let mut variables: Vec<(String, String)> = Vec::new();

        for (name, config) in &database.connections {
            if let Some((source, copy)) = copy(name, config, &copies).await? {
                copies.push((source, copy.clone()));
                variables.push((super::variable(name), copy));
            }
        }

        Env::set(MODE, "copy");

        for (name, copy) in variables {
            Env::set(name, copy);
        }

        Ok(())
    }

    /// The copy of the database of a connection, with its source, or `None` for a driver
    /// without copies.
    async fn copy(
        name: &str,
        config: &crate::ConnectionConfig,
        copies: &[(String, String)],
    ) -> Result<Option<(String, String)>, DatabaseError> {
        #[cfg(feature = "postgres")]
        if config.driver == "postgres" {
            let driver = crate::PostgresDriver::new(name, config)?;
            let source = driver.source_key();

            if let Some((_, copy)) = copies.iter().find(|(key, _)| *key == source) {
                return Ok(Some((source, copy.clone())));
            }

            let copy = driver.copy_for_test().await?;

            return Ok(Some((source, copy)));
        }

        let _ = (name, config, copies);
        Ok(None)
    }
}

/// Without the feature `testing`, a test cannot copy its database.
#[cfg(not(feature = "testing"))]
pub(crate) async fn copy_databases() -> Result<(), DatabaseError> {
    Err(DatabaseError::InvalidOption {
        connection: String::new(),
        option: "testing",
        reason: "`database = copy` needs the feature `testing` of `athenna-database` (`test` of \
                 `athenna`)"
            .into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_variable_of_a_connection_is_in_capitals() {
        assert_eq!(variable("postgres"), "ATHENNA_TEST_DATABASE_POSTGRES");
        assert_eq!(variable("read-only"), "ATHENNA_TEST_DATABASE_READ_ONLY");
    }
}
