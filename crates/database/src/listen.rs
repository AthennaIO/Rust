//! What each query tells after it runs: `DB_DEBUG`, the slow queries, `Database::listen()`
//! and the count of `Database::assert_query_count()`. Never the values.

use std::fmt;
use std::panic::Location;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use crate::ConnectionConfig;

/// A query that ran, for [`Database::listen()`](crate::Database::listen). It has the SQL,
/// never the values.
///
/// # Examples
///
/// ```
/// use athenna_database::{Database, QueryExecuted};
///
/// Database::listen(|query: &QueryExecuted| {
///     println!("{} took {:?} at {:?}", query.sql, query.time, query.place);
/// });
/// ```
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct QueryExecuted {
    /// The SQL, as `SELECT * FROM users WHERE id = ?`.
    pub sql: String,
    /// The name of the connection, as `postgres`.
    pub connection: String,
    /// How long it took.
    pub time: Duration,
    /// Where the code of the application wrote it, as `src/users.rs:42:9`, when Athenna
    /// knows it.
    pub place: Option<&'static Location<'static>>,
    /// Whether it failed.
    pub failed: bool,
}

type Listener = Arc<dyn Fn(&QueryExecuted) + Send + Sync>;

static LISTENERS: RwLock<Vec<Listener>> = RwLock::new(Vec::new());

/// The queries that ran in the process, for `Database::assert_query_count()`.
static QUERIES: AtomicU64 = AtomicU64::new(0);

/// The count of the last `Database::assert_query_count()`.
#[cfg_attr(not(feature = "testing"), allow(dead_code))]
static COUNTED: AtomicU64 = AtomicU64::new(0);

/// Call the function after each query.
pub(crate) fn listen(listener: impl Fn(&QueryExecuted) + Send + Sync + 'static) {
    LISTENERS
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Arc::new(listener));
}

/// Whether anything reads the SQL of the queries of the connection, which is copied then.
pub(crate) fn wants_sql(config: &ConnectionConfig) -> bool {
    config.debug == Some(true)
        || config.slow_query.is_some()
        || !LISTENERS
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
}

/// A place of the code for a log, or nothing.
struct Place(Option<&'static Location<'static>>);

impl fmt::Display for Place {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(place) => write!(formatter, "{place}"),
            None => Ok(()),
        }
    }
}

/// Count a query, and tell what it did when something reads it: the log of `DB_DEBUG`, the
/// warning of a slow query and the listeners.
pub(crate) fn executed(config: &ConnectionConfig, query: Option<QueryExecuted>) {
    QUERIES.fetch_add(1, Ordering::Relaxed);

    let Some(query) = query else {
        return;
    };

    let milliseconds = query.time.as_secs_f64() * 1000.0;

    if config.debug == Some(true) {
        tracing::info!(
            target: "athenna_database",
            connection = %query.connection,
            time_ms = milliseconds,
            place = %Place(query.place),
            failed = query.failed,
            sql = %query.sql,
            "Query"
        );
    }

    if let Some(limit) = config.slow_query
        && query.time >= limit
    {
        tracing::warn!(
            target: "athenna_database",
            connection = %query.connection,
            time_ms = milliseconds,
            place = %Place(query.place),
            sql = %query.sql,
            "Slow query"
        );
    }

    let listeners = LISTENERS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();

    for listener in listeners {
        listener(&query);
    }
}

/// How many queries ran since the last call.
#[cfg(feature = "testing")]
pub(crate) fn take_count() -> u64 {
    let now = QUERIES.load(Ordering::Acquire);

    now - COUNTED.swap(now, Ordering::AcqRel)
}
