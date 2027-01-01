//! `Database::lock()`: a lock by name that one holder at a time keeps, among every process
//! of the database.

use std::collections::HashMap;
use std::future::{Future, IntoFuture};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use tokio::sync::OwnedMutexGuard;

use crate::transaction::TransactionOptions;
use crate::{Connection, DatabaseError, Statement, Transaction, Value};

/// The function of `Database::lock()`, run while the lock is held: await it to run it.
///
/// # Examples
///
/// ```no_run
/// use std::time::Duration;
///
/// use athenna_database::{Database, DatabaseError};
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let sent = Database::lock("invoices:7", async || Ok::<bool, DatabaseError>(true))
///     .timeout(Duration::from_secs(5))
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a lock does nothing until it is awaited"]
pub struct InLock<'a, F> {
    connection: Result<Connection, DatabaseError>,
    key: String,
    function: F,
    timeout: Option<Duration>,
    // The function may borrow what lives `'a`, as `&self` of a service.
    borrow: std::marker::PhantomData<&'a ()>,
}

impl<F> std::fmt::Debug for InLock<'_, F> {
    /// The key and the timeout: a key names something of the application, never a secret.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InLock")
            .field("key", &self.key)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl<F> InLock<'_, F> {
    pub(crate) fn new(
        connection: Result<Connection, DatabaseError>,
        key: String,
        function: F,
    ) -> Self {
        Self {
            connection,
            key,
            function,
            timeout: None,
            borrow: std::marker::PhantomData,
        }
    }

    /// Wait this long at most for the lock, then fail with
    /// [`DatabaseError::LockTimeout`]. Zero tries once. Without it, the wait lasts until the
    /// lock is free, longer than the `statement_timeout` of the connection. A connection of
    /// the pool is not the lock: the wait for one follows the `acquire_timeout` of the pool.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use std::time::Duration;
    ///
    /// use athenna_database::{Database, DatabaseError};
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// match Database::lock("reports:daily", async || Ok::<(), DatabaseError>(()))
    ///     .timeout(Duration::ZERO)
    ///     .await
    /// {
    ///     Err(DatabaseError::LockTimeout { .. }) => println!("Another server builds it"),
    ///     result => result?,
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
}

impl<'a, T, E, F, Fut> IntoFuture for InLock<'a, F>
where
    T: Send + 'a,
    E: From<DatabaseError> + Send + 'a,
    F: FnOnce() -> Fut + Send + 'a,
    Fut: Future<Output = Result<T, E>> + Send + 'a,
{
    type Output = Result<T, E>;
    type IntoFuture = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let connection = self.connection?;
            // A timeout too long for the clock waits forever.
            let deadline = self
                .timeout
                .and_then(|timeout| Instant::now().checked_add(timeout));
            let turn = turn(&connection, &self.key, deadline).await?;
            let lock = hold(&connection, &self.key, deadline).await?;
            let result = (self.function)().await;

            // The function is done: the lock goes with its connection anyway, and an error
            // here would make the caller run the function again.
            let released = match &result {
                Ok(_) => lock.commit().await,
                Err(_) => lock.rollback().await,
            };

            if let Err(error) = released {
                tracing::warn!(lock = %self.key, %error, "Lock not released");
            }

            // The next task of this process waits for the database only now.
            drop(turn);

            result
        })
    }
}

/// How long a task waits for the lock in the database at a time.
const SLICE: Duration = Duration::from_secs(1);

/// The locks that the tasks of this process hold or wait for, by connection and name.
type Queues = HashMap<(String, String), Weak<tokio::sync::Mutex<()>>>;

static QUEUES: Mutex<Option<Queues>> = Mutex::new(None);

/// Wait for the turn of this task among the tasks of this process that want the lock, in
/// the order they came, and keep it until the lock ends: only the task with the turn takes
/// a connection of the pool, so the others never take the connections that the function
/// of the holder needs.
async fn turn(
    connection: &Connection,
    key: &str,
    deadline: Option<Instant>,
) -> Result<OwnedMutexGuard<()>, DatabaseError> {
    let queue = {
        let mut queues = QUEUES.lock().unwrap_or_else(PoisonError::into_inner);
        let queues = queues.get_or_insert_with(HashMap::new);
        let name = (connection.name().to_string(), key.to_string());

        // A queue lives while a task holds it or waits for it.
        queues.retain(|_, queue| queue.strong_count() > 0);

        match queues.get(&name).and_then(Weak::upgrade) {
            Some(queue) => queue,
            None => {
                let queue = Arc::new(tokio::sync::Mutex::new(()));

                queues.insert(name, Arc::downgrade(&queue));
                queue
            }
        }
    };

    match deadline {
        None => Ok(queue.lock_owned().await),
        // A free turn is taken even with a timeout of zero.
        Some(deadline) => tokio::time::timeout_at(deadline.into(), queue.lock_owned())
            .await
            .map_err(|_| DatabaseError::LockTimeout { name: key.into() }),
    }
}

/// Take the lock in a transaction of its own, which holds it until its end: a commit, a
/// rollback, or its connection that closes, so no lock outlives its process.
async fn hold(
    connection: &Connection,
    key: &str,
    deadline: Option<Instant>,
) -> Result<Transaction, DatabaseError> {
    if !connection.capabilities().advisory_locks {
        return Err(connection.named(DatabaseError::NotSupported {
            driver: String::new(),
            method: "lock",
        }));
    }

    // In a test, the transaction of the test opens first: while it is open, a copy of the
    // database, which needs nobody in it, waits. The tests of other processes share the
    // database, so the name of the lock is of this process.
    let name = match connection.test_root().await? {
        Some(_) => crate::testing::lock_name(key),
        None => key.to_string(),
    };

    // Never a savepoint: the lock ends with its own transaction, not with the task's.
    let lock = Transaction::alone(connection.clone(), TransactionOptions::default()).await?;
    // Only `.timeout()` ends the wait, and a timeout of the transaction would end the lock
    // while the function runs. `transaction_timeout` is of PostgreSQL 17: an older server
    // has no row for it.
    let settings = Statement::new(
        "SELECT set_config(name, '0', true) FROM pg_settings WHERE name IN \
         ('statement_timeout', 'idle_in_transaction_session_timeout', 'transaction_timeout')",
        Vec::new(),
    );

    lock.execute_quietly(settings).await?;

    // The wait goes in slices: a task that stops waiting, as a request whose client left,
    // gives its connection back at the end of a slice, not when the lock is free.
    loop {
        let slice = deadline.map_or(SLICE, |deadline| {
            deadline
                .saturating_duration_since(Instant::now())
                .min(SLICE)
        });
        // `0` would wait forever.
        let milliseconds = slice.as_millis().max(1);
        let wait = Statement::new(
            "SELECT set_config('lock_timeout', ?, true)",
            vec![Value::Text(format!("{milliseconds}ms"))],
        );
        let take = Statement::new(
            "SELECT pg_advisory_xact_lock(hashtextextended(?, 0))",
            vec![Value::Text(name.clone())],
        );

        match lock.try_quietly(vec![wait, take]).await {
            Ok(()) => return Ok(lock),
            Err(DatabaseError::Query {
                code: Some(code), ..
            }) if code == "55P03" => {
                if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    return Err(DatabaseError::LockTimeout { name: key.into() });
                }
            }
            Err(error) => return Err(error),
        }
    }
}
