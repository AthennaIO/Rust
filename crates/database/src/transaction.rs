/// How a transaction sees the changes of the others, as `ISOLATION LEVEL` of SQL.
///
/// # Examples
///
/// ```
/// use athenna_database::{Isolation, TransactionOptions};
///
/// let options = TransactionOptions::default().isolation(Isolation::Serializable);
///
/// assert_eq!(options.isolation, Some(Isolation::Serializable));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Isolation {
    /// Each statement sees what was committed before it started. The default of PostgreSQL.
    ReadCommitted,
    /// Every statement sees what was committed before the transaction started.
    RepeatableRead,
    /// As if the transactions ran one after the other. A conflict fails with `40001`, which
    /// `.attempts()` retries.
    Serializable,
}

impl Isolation {
    /// The words of SQL, as `SERIALIZABLE`.
    #[cfg_attr(not(feature = "postgres"), allow(dead_code))]
    pub(crate) fn sql(self) -> &'static str {
        match self {
            Self::ReadCommitted => "READ COMMITTED",
            Self::RepeatableRead => "REPEATABLE READ",
            Self::Serializable => "SERIALIZABLE",
        }
    }
}

/// The options of a transaction that a driver receives in [`Driver::begin()`].
///
/// [`Driver::begin()`]: crate::Driver::begin
///
/// # Examples
///
/// ```
/// use athenna_database::TransactionOptions;
///
/// let options = TransactionOptions::default().read_only();
///
/// assert!(options.read_only);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TransactionOptions {
    /// The isolation, or the one of the database.
    pub isolation: Option<Isolation>,
    /// The transaction only reads.
    pub read_only: bool,
}

impl TransactionOptions {
    /// With the isolation.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::{Isolation, TransactionOptions};
    ///
    /// let options = TransactionOptions::default().isolation(Isolation::RepeatableRead);
    ///
    /// assert_eq!(options.isolation, Some(Isolation::RepeatableRead));
    /// ```
    pub fn isolation(mut self, isolation: Isolation) -> Self {
        self.isolation = Some(isolation);
        self
    }

    /// Only reads.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::TransactionOptions;
    ///
    /// assert!(TransactionOptions::default().read_only().read_only);
    /// ```
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    /// The `BEGIN` of SQL with these options.
    #[cfg_attr(not(feature = "postgres"), allow(dead_code))]
    pub(crate) fn begin_sql(&self) -> String {
        let mut sql = String::from("BEGIN");

        if let Some(isolation) = self.isolation {
            sql.push_str(" ISOLATION LEVEL ");
            sql.push_str(isolation.sql());
        }

        if self.read_only {
            sql.push_str(" READ ONLY");
        }

        sql
    }
}

use std::future::{Future, IntoFuture};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use tokio::sync::{Mutex, OwnedMutexGuard};

use crate::driver::DynSession;
use crate::{Connection, DatabaseError, Helper, Record, Statement};

/// A function of `after_commit`, kept until the commit.
type Callback = Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send>;

tokio::task_local! {
    /// The transactions of the task.
    static SCOPES: Stack;
}

/// The transactions open in a task, the innermost last, and the connections whose
/// transactions it left with `outside_transaction()`.
#[derive(Clone, Default)]
struct Stack {
    open: Vec<Scope>,
    left: Vec<String>,
}

/// The savepoint around each statement of the transaction of a test that runs outside the
/// transactions of the application: a failure undoes only that statement, as in production,
/// where it runs alone.
const STATEMENT: &str = "athenna_statement";

/// How long a statement waits for the transaction of a test while another task holds it.
const WAIT: Duration = Duration::from_secs(10);

/// The connection of a transaction, and where its nested ones are.
pub(crate) struct Slot {
    session: Option<Box<dyn DynSession>>,
    /// A savepoint of a nested transaction that was cancelled: undone before the next
    /// statement.
    cancelled: Option<String>,
    /// The first statement that failed here: PostgreSQL refuses the next ones, and turns
    /// the commit into a rollback without an error, so the transaction fails instead.
    failed: Option<String>,
    /// For a nested transaction: the slot of its parent, held while it runs, and its
    /// savepoint.
    parent: Option<(OwnedMutexGuard<Slot>, String)>,
}

/// One transaction open in a task, root or nested.
#[derive(Clone)]
pub(crate) struct Scope {
    pub(crate) connection: String,
    slot: Arc<Mutex<Slot>>,
    after_commit: Arc<std::sync::Mutex<Vec<Callback>>>,
    /// A statement failed with a deadlock or a conflict of serialization, so `.attempts()`
    /// may run the function again.
    conflict: Arc<AtomicBool>,
    depth: usize,
    /// The transaction of a test, shared by every task of the process and never committed.
    test: bool,
}

/// A statement for the slot of a transaction.
enum Work {
    Fetch(Statement),
    Execute(Statement),
}

/// What a statement returned.
enum Done {
    Rows(Vec<Record>),
    Changed(u64),
}

impl Work {
    async fn run(self, session: &mut Box<dyn DynSession>) -> Result<Done, DatabaseError> {
        match self {
            Self::Fetch(statement) => session.fetch(statement).await.map(Done::Rows),
            Self::Execute(statement) => session.execute(statement).await.map(Done::Changed),
        }
    }
}

impl Scope {
    fn new(connection: &str, session: Box<dyn DynSession>) -> Self {
        Self {
            connection: connection.into(),
            slot: Arc::new(Mutex::new(Slot {
                session: Some(session),
                cancelled: None,
                failed: None,
                parent: None,
            })),
            after_commit: Arc::default(),
            conflict: Arc::default(),
            depth: 0,
            test: false,
        }
    }

    /// The transaction of a test, that every task of the process shares.
    #[cfg_attr(not(feature = "testing"), allow(dead_code))]
    pub(crate) fn test(connection: &str, session: Box<dyn DynSession>) -> Self {
        Self {
            test: true,
            ..Self::new(connection, session)
        }
    }

    /// The slot of the transaction. The one of a test is shared by every task, so a task
    /// waits for another, within a limit.
    async fn wait(&self) -> Result<OwnedMutexGuard<Slot>, DatabaseError> {
        if !self.test {
            return Ok(self.slot.clone().lock_owned().await);
        }

        // The transaction that this task left holds the connection of the test, and waits
        // for this statement.
        if left(&self.connection) {
            return Err(DatabaseError::Query {
                code: None,
                message: "`Database::outside_transaction()` inside a transaction cannot query \
                          in a test, whose only connection the transaction holds: give the \
                          test `#[athenna::test(database = copy)]`"
                    .into(),
            });
        }

        tokio::time::timeout(WAIT, self.slot.clone().lock_owned())
            .await
            .map_err(|_| DatabaseError::Query {
                code: None,
                message: format!(
                    "the statement waited {} s for the only connection of the test, which \
                     another transaction holds, as a task of `tokio::spawn` awaited inside \
                     `Database::transaction()`, or a query outside the transaction of \
                     `start_transaction()` while it is open: give the test \
                     `#[athenna::test(database = copy)]`",
                    WAIT.as_secs()
                ),
            })
    }

    /// Run a statement alone in the transaction of a test, in a savepoint.
    async fn alone(&self, work: Work) -> Result<Done, DatabaseError> {
        let mut slot = self.wait().await?;

        ready(&mut slot).await?.savepoint(STATEMENT).await?;

        // Dropped before its end, as by a timeout, the next statement undoes it.
        slot.cancelled = Some(STATEMENT.into());

        let session = slot.session.as_mut().ok_or_else(gone)?;
        let result = work.run(session).await;
        let ended = match &result {
            Ok(_) => session.release(STATEMENT).await,
            Err(_) => match session.rollback_to(STATEMENT).await {
                Ok(()) => session.release(STATEMENT).await,
                Err(error) => Err(error),
            },
        };

        slot.cancelled = None;
        ended?;
        result
    }

    /// Run a statement in the transaction.
    pub(crate) async fn fetch(&self, statement: Statement) -> Result<Vec<Record>, DatabaseError> {
        if self.test {
            return match self.alone(Work::Fetch(statement)).await? {
                Done::Rows(rows) => Ok(rows),
                Done::Changed(_) => Ok(Vec::new()),
            };
        }

        // Alone in a savepoint, as in a test: its failure leaves the transaction as it was.
        if statement.is_guarded() {
            let result = self
                .alone(Work::Fetch(statement))
                .await
                .map(|done| match done {
                    Done::Rows(rows) => rows,
                    Done::Changed(_) => Vec::new(),
                });

            self.watch(&result);
            return result;
        }

        let mut slot = self.slot.lock().await;
        let session = ready(&mut slot).await?;
        let result = session.fetch(statement).await;

        self.watch(&result);
        fail(&mut slot, &result);
        result
    }

    /// Run a statement in the transaction and return how many rows it changed.
    pub(crate) async fn execute(&self, statement: Statement) -> Result<u64, DatabaseError> {
        if self.test {
            return match self.alone(Work::Execute(statement)).await? {
                Done::Changed(changed) => Ok(changed),
                Done::Rows(rows) => Ok(rows.len() as u64),
            };
        }

        let mut slot = self.slot.lock().await;
        let session = ready(&mut slot).await?;
        let result = session.execute(statement).await;

        self.watch(&result);
        fail(&mut slot, &result);
        result
    }

    /// Remember a deadlock or a conflict of serialization.
    fn watch<T>(&self, result: &Result<T, DatabaseError>) {
        if let Err(DatabaseError::Query {
            code: Some(code), ..
        }) = result
            && (code == "40001" || code == "40P01")
        {
            self.conflict.store(true, Ordering::Release);
        }
    }

    /// Keep a function for after the commit of the root transaction.
    fn push(&self, callback: Callback) {
        self.after_commit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(callback);
    }

    fn take_callbacks(&self) -> Vec<Callback> {
        std::mem::take(
            &mut *self
                .after_commit
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }
}

/// Remember the first statement of the slot that failed in the database, which aborts
/// the transaction. An error found before the database ran it, as a value of a wrong
/// type, aborts nothing.
fn fail<T>(slot: &mut Slot, result: &Result<T, DatabaseError>) {
    let Err(error) = result else {
        return;
    };
    let aborts = matches!(
        error,
        DatabaseError::Query { code: Some(_), .. }
            | DatabaseError::UniqueViolation { .. }
            | DatabaseError::NotNullViolation { .. }
            | DatabaseError::ForeignKeyViolation { .. }
            | DatabaseError::CheckViolation { .. }
            | DatabaseError::QueryTimeout { .. }
            | DatabaseError::LockTimeout { .. }
    );

    if aborts && slot.failed.is_none() {
        slot.failed = Some(error.to_string());
    }
}

/// Whether the transaction still refuses statements after one failed: the function may
/// have undone the failure itself, as with `ROLLBACK TO` a savepoint of its own.
async fn aborted(slot: &mut Slot, failed: Option<String>) -> Option<String> {
    let failed = failed?;
    let session = ready(slot).await.ok()?;
    let probe = session.fetch(Statement::new("SELECT 1", Vec::new())).await;

    match probe {
        Err(DatabaseError::Query {
            code: Some(code), ..
        }) if code == "25P02" => Some(failed),
        _ => None,
    }
}

/// The error of a transaction whose function returned `Ok` after a statement failed:
/// PostgreSQL already undid it.
fn rolled_back(failed: String) -> DatabaseError {
    DatabaseError::Query {
        code: Some("25P02".into()),
        message: format!("a statement of the transaction failed, so it rolled back: {failed}"),
    }
}

/// The session of a slot, after undoing a nested transaction that was cancelled.
async fn ready(slot: &mut Slot) -> Result<&mut Box<dyn DynSession>, DatabaseError> {
    let session = slot.session.as_mut().ok_or_else(gone)?;

    if let Some(savepoint) = slot.cancelled.take() {
        session.rollback_to(&savepoint).await?;
        session.release(&savepoint).await?;
    }

    Ok(session)
}

/// The error of a transaction whose connection is gone, after a commit, a rollback, or a
/// nested transaction that was cancelled while a query ran.
fn gone() -> DatabaseError {
    DatabaseError::Query {
        code: None,
        message: "the transaction already ended".into(),
    }
}

/// The innermost transaction of the connection open in this task.
pub(crate) fn current(connection: &str) -> Option<Scope> {
    SCOPES
        .try_with(|stack| {
            stack
                .open
                .iter()
                .rev()
                .find(|scope| scope.connection == connection)
                .cloned()
        })
        .ok()
        .flatten()
}

/// Whether the task left a transaction of the connection with `outside_transaction()`.
fn left(connection: &str) -> bool {
    SCOPES
        .try_with(|stack| stack.left.iter().any(|left| left == connection))
        .unwrap_or(false)
}

/// Run a future with one more transaction open.
fn enter<F: Future>(scope: Scope, future: F) -> impl Future<Output = F::Output> {
    let mut stack = SCOPES.try_with(Clone::clone).unwrap_or_default();

    stack.open.push(scope);
    SCOPES.scope(stack, future)
}

/// Run a future without the transactions of the task.
pub(crate) fn outside<F: Future>(future: F) -> impl Future<Output = F::Output> {
    let stack = SCOPES
        .try_with(|stack| {
            let mut left = stack.left.clone();

            left.extend(stack.open.iter().map(|scope| scope.connection.clone()));
            Stack {
                open: Vec::new(),
                left,
            }
        })
        .unwrap_or_default();

    SCOPES.scope(stack, future)
}

/// Keep a function for after the commit of the transaction of the connection around this
/// task, or run it now when there is none.
pub(crate) async fn after_commit(connection: &str, callback: Callback) {
    match current(connection) {
        Some(scope) => scope.push(callback),
        None => callback().await,
    }
}

/// Run the function in a new transaction of the connection, or in a savepoint of the one
/// that is open, and commit when it returns `Ok`.
pub(crate) async fn run<T, E, F, Fut>(
    connection: &Connection,
    options: TransactionOptions,
    attempts: u32,
    mut function: F,
) -> Result<T, E>
where
    F: FnMut() -> Fut + Send,
    Fut: Future<Output = Result<T, E>> + Send,
    E: From<DatabaseError>,
{
    if let Some(parent) = current(connection.name()) {
        let nest = Nest {
            conflict: parent.conflict.clone(),
            read_only: false,
        };

        return nested(parent, function(), nest).await;
    }

    // In a test, the transaction of the application is a savepoint of the one of the test.
    if let Some(root) = connection.test_root().await? {
        let mut attempt = 1;

        loop {
            let nest = Nest {
                conflict: Arc::default(),
                read_only: options.read_only,
            };
            let conflict = nest.conflict.clone();

            match nested(root.clone(), function(), nest).await {
                Err(_) if conflict.load(Ordering::Acquire) && attempt < attempts => attempt += 1,
                ended => return ended,
            }
        }
    }

    let mut attempt = 1;

    loop {
        let session = connection.begin(options).await?;
        let scope = Scope::new(connection.name(), session);
        let result = enter(scope.clone(), function()).await;
        let mut slot = scope.slot.lock().await;
        // A nested transaction that was cancelled is undone before the commit.
        let repaired = ready(&mut slot).await.map(drop);
        let failed = slot.failed.take().filter(|_| result.is_ok());
        let failed = aborted(&mut slot, failed).await;
        let session = slot.session.take();

        drop(slot);

        let result = match (result, repaired, failed) {
            (Ok(_), Err(error), _) => Err(error.into()),
            (Ok(_), Ok(()), Some(failed)) => Err(rolled_back(failed).into()),
            (result, _, _) => result,
        };
        let ended = match (result, session) {
            (Ok(value), Some(session)) => match watched(&scope, session.commit().await) {
                Ok(()) => {
                    for callback in scope.take_callbacks() {
                        callback().await;
                    }

                    Ok(value)
                }
                Err(error) => Err(error.into()),
            },
            (Ok(_), None) => Err(gone().into()),
            (Err(error), Some(session)) => {
                // The error of the function matters more than the one of the rollback.
                let _ = session.rollback().await;
                Err(error)
            }
            (Err(error), None) => Err(error),
        };

        match ended {
            // A conflict may come from a statement or from the commit.
            Err(_) if scope.conflict.load(Ordering::Acquire) && attempt < attempts => attempt += 1,
            ended => return ended,
        }
    }
}

/// The result of a commit, after remembering a conflict, which `.attempts()` retries.
fn watched(scope: &Scope, result: Result<(), DatabaseError>) -> Result<(), DatabaseError> {
    scope.watch(&result);
    result
}

/// What a nested transaction shares with its parent.
struct Nest {
    /// Where it says that a statement had a conflict, for `.attempts()`.
    conflict: Arc<AtomicBool>,
    /// Only for the transaction of a test, whose savepoints may only read.
    read_only: bool,
}

/// A savepoint in the transaction of the parent, which holds its connection until it ends.
async fn savepoint(parent: &Scope, nest: Nest) -> Result<Scope, DatabaseError> {
    let mut guard = parent.wait().await?;

    ready(&mut guard).await?;

    let savepoint = format!("athenna_{}", parent.depth + 1);
    let mut session = guard.session.take().ok_or_else(gone)?;
    let mut opened = session.savepoint(&savepoint).await;

    // `ROLLBACK TO` brings the mode back, so the transaction of the test may write again.
    if opened.is_ok() && nest.read_only {
        let sql = Statement::new("SET LOCAL transaction_read_only = on", Vec::new());

        opened = match session.execute(sql).await {
            Ok(_) => Ok(()),
            Err(error) => {
                let _ = session.rollback_to(&savepoint).await;
                let _ = session.release(&savepoint).await;
                Err(error)
            }
        };
    }

    if let Err(error) = opened {
        guard.session = Some(session);
        return Err(error);
    }

    Ok(Scope {
        connection: parent.connection.clone(),
        slot: Arc::new(Mutex::new(Slot {
            session: Some(session),
            cancelled: None,
            failed: None,
            parent: Some((guard, savepoint)),
        })),
        after_commit: Arc::default(),
        conflict: nest.conflict,
        depth: parent.depth + 1,
        test: false,
    })
}

/// End the savepoint of a slot, keeping what it did or not, and give the connection back
/// to the parent.
async fn end_savepoint(slot: &mut Slot, keep: bool) -> Result<(), DatabaseError> {
    let savepoint = slot
        .parent
        .as_ref()
        .map(|(_, savepoint)| savepoint.clone())
        .ok_or_else(gone)?;
    let ended = match ready(slot).await {
        Ok(session) if keep => session.release(&savepoint).await,
        // Undoing the savepoint makes the transaction of the parent usable again.
        Ok(session) => match session.rollback_to(&savepoint).await {
            Ok(()) => session.release(&savepoint).await,
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    };

    if let Some((mut guard, _)) = slot.parent.take() {
        guard.session = slot.session.take();

        // The savepoint stayed: the transaction of the parent cannot commit.
        if let (Err(error), None) = (&ended, &guard.failed) {
            guard.failed = Some(error.to_string());
        }
    }

    ended
}

/// Run the future in a savepoint of the transaction, as a transaction inside it: every
/// statement of the future stays, or none, even when one fails before the database runs
/// it, as a value of a wrong type, which does not end a transaction of PostgreSQL.
pub(crate) async fn within<T, Fut>(scope: Scope, body: Fut) -> Result<T, DatabaseError>
where
    Fut: Future<Output = Result<T, DatabaseError>> + Send,
{
    let nest = Nest {
        conflict: scope.conflict.clone(),
        read_only: false,
    };

    nested(scope, body, nest).await
}

/// A transaction inside another: a savepoint that holds the connection for its whole
/// body, so two of them never mix their statements. While it runs, its slot holds the
/// guard of the parent; when the slot drops, even on a cancel, the connection goes back.
async fn nested<T, E, Fut>(parent: Scope, body: Fut, nest: Nest) -> Result<T, E>
where
    Fut: Future<Output = Result<T, E>> + Send,
    E: From<DatabaseError>,
{
    let read_only = nest.read_only;
    let child = savepoint(&parent, nest).await?;
    let result = enter(child.clone(), body).await;
    let mut slot = child.slot.lock().await;
    let failed = slot.failed.take().filter(|_| result.is_ok());
    let failed = aborted(&mut slot, failed).await;
    // A savepoint that only reads has nothing to keep.
    let keep = result.is_ok() && failed.is_none() && !read_only;
    let ended = end_savepoint(&mut slot, keep).await;

    drop(slot);

    match (result.is_ok(), ended, failed) {
        (true, Ok(()), None) => {
            for callback in child.take_callbacks() {
                // Nothing commits the transaction of a test: the end of the savepoint is the
                // commit of the application.
                match parent.test {
                    true => callback().await,
                    false => parent.push(callback),
                }
            }

            result
        }
        (true, Ok(()), Some(failed)) => Err(rolled_back(failed).into()),
        (true, Err(error), _) => Err(error.into()),
        (false, _, _) => result,
    }
}

impl Drop for Slot {
    /// A nested transaction that ends without giving its connection back, as when its
    /// future is dropped: the parent receives it, and undoes the savepoint before its
    /// next statement.
    fn drop(&mut self) {
        if let (Some((mut guard, savepoint)), Some(session)) =
            (self.parent.take(), self.session.take())
        {
            guard.session = Some(session);
            guard.cancelled = Some(savepoint);
        }
    }
}

/// A transaction opened by `Database::start_transaction()`: its queries go
/// through it, as `trx.raw(..)`, until `commit()` or `rollback()`. Dropped without either,
/// it rolls back.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::Database;
///
/// # async fn example() -> Result<(), athenna_database::DatabaseError> {
/// let trx = Database::start_transaction().await?;
///
/// trx.raw("UPDATE users SET active = false WHERE id = ?").bind(7).execute().await?;
/// trx.commit().await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a transaction rolls back when it is dropped without `commit()`"]
pub struct Transaction {
    connection: Connection,
    scope: Scope,
}

impl std::fmt::Debug for Transaction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Transaction")
            .field("connection", &self.connection.name())
            .finish_non_exhaustive()
    }
}

impl Transaction {
    /// Its connection and its scope, for a query that runs in it.
    pub(crate) fn parts(&self) -> (Connection, Scope) {
        (self.connection.clone(), self.scope.clone())
    }

    pub(crate) async fn begin(
        connection: Connection,
        options: TransactionOptions,
    ) -> Result<Self, DatabaseError> {
        // In a test, a savepoint of the transaction of the test, until its end.
        if let Some(root) = connection.test_root().await? {
            let nest = Nest {
                conflict: Arc::default(),
                read_only: options.read_only,
            };
            let scope = savepoint(&root, nest).await?;

            return Ok(Self { connection, scope });
        }

        Self::alone(connection, options).await
    }

    /// Run a statement of Athenna in the transaction, as `BEGIN` and the savepoints: the
    /// count of queries, the log and the listeners never see it.
    pub(crate) async fn execute_quietly(
        &self,
        statement: crate::Statement,
    ) -> Result<u64, DatabaseError> {
        self.scope
            .execute(statement)
            .await
            .map_err(|error| self.connection.named(error))
    }

    /// Run statements of Athenna in a savepoint of the transaction, quietly as
    /// `execute_quietly()`: when one fails, the savepoint undoes them, and the transaction
    /// goes on as before. Only for a transaction of [`Transaction::alone()`].
    pub(crate) async fn try_quietly(
        &self,
        statements: Vec<crate::Statement>,
    ) -> Result<(), DatabaseError> {
        const SAVEPOINT: &str = "athenna_try";

        let mut slot = self.scope.slot.lock().await;
        let session = ready(&mut slot).await?;

        session.savepoint(SAVEPOINT).await?;

        let mut ran = Ok(());

        for statement in statements {
            if let Err(error) = session.execute(statement).await {
                ran = Err(error);
                break;
            }
        }

        let ended = match &ran {
            Ok(()) => session.release(SAVEPOINT).await,
            Err(_) => match session.rollback_to(SAVEPOINT).await {
                Ok(()) => session.release(SAVEPOINT).await,
                Err(error) => Err(error),
            },
        };

        // A savepoint that did not end breaks the transaction: its error comes first.
        ended.and(ran).map_err(|error| self.connection.named(error))
    }

    /// A transaction of the driver, never a savepoint: of the task's transaction, of the
    /// test's, or of another.
    pub(crate) async fn alone(
        connection: Connection,
        options: TransactionOptions,
    ) -> Result<Self, DatabaseError> {
        let session = connection.begin(options).await?;
        let scope = Scope::new(connection.name(), session);

        Ok(Self { connection, scope })
    }

    /// A query of SQL in this transaction. See `Database::raw()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    /// let users = trx.raw("SELECT * FROM users FOR UPDATE").fetch_all().await?;
    /// # Ok(())
    /// # }
    /// ```
    #[track_caller]
    pub fn raw(&self, sql: impl Into<crate::RawSql>) -> crate::Raw {
        crate::Raw::new(
            crate::raw::Target::Transaction(self.connection.clone(), self.scope.clone()),
            sql.into(),
        )
    }

    /// A query of a table inside the transaction. See [`crate::QueryBuilder`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    /// let stock = trx.table("stock").filter(col("id").eq(7)).find_or_fail().await?;
    ///
    /// trx.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    #[track_caller]
    pub fn table(&self, table: impl Into<String>) -> crate::QueryBuilder {
        crate::QueryBuilder::new(
            crate::raw::Target::Transaction(self.connection.clone(), self.scope.clone()),
            table.into(),
            std::panic::Location::caller(),
        )
    }

    /// Remove every row of the table, inside the transaction: in PostgreSQL, a rollback
    /// brings them back.
    ///
    /// # Errors
    ///
    /// The error of the database, as a table that does not exist.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    ///
    /// trx.truncate("sessions").await?;
    /// trx.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn truncate(&self, table: &str) -> Result<(), DatabaseError> {
        self.run(Helper::Truncate(table.into())).await
    }

    /// Remove the table, when it exists, inside the transaction: in PostgreSQL, a rollback
    /// brings it back.
    ///
    /// # Errors
    ///
    /// The error of the database, as a table that other tables point to.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    ///
    /// trx.drop_table("old_orders").await?;
    /// trx.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn drop_table(&self, table: &str) -> Result<(), DatabaseError> {
        self.run(Helper::DropTable(table.into())).await
    }

    /// Run a statement of the driver that changes the schema, inside the transaction.
    async fn run(&self, helper: Helper) -> Result<(), DatabaseError> {
        let statement = self.connection.helper(helper)?;

        self.connection
            .execute_in(&self.scope, statement)
            .await
            .map(|_| ())
    }

    /// The connection of the transaction.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    ///
    /// assert_eq!(trx.connection().name(), "postgres");
    /// # Ok(())
    /// # }
    /// ```
    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// Keep what the transaction did, then run its functions of `after_commit`.
    ///
    /// # Errors
    ///
    /// The error of the database, as a conflict of serialization.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    ///
    /// trx.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn commit(self) -> Result<(), DatabaseError> {
        let mut slot = self.scope.slot.lock().await;
        let repaired = ready(&mut slot).await.map(drop);
        let failed = slot.failed.take();
        let failed = aborted(&mut slot, failed).await;

        // A savepoint of the transaction of a test.
        if slot.parent.is_some() {
            let ended = end_savepoint(&mut slot, repaired.is_ok() && failed.is_none()).await;

            drop(slot);
            repaired?;

            if let Some(failed) = failed {
                return Err(rolled_back(failed));
            }

            ended?;

            for callback in self.scope.take_callbacks() {
                callback().await;
            }

            return Ok(());
        }

        let session = slot.session.take().ok_or_else(gone)?;

        drop(slot);

        if let Err(error) = repaired {
            let _ = session.rollback().await;
            return Err(error);
        }

        if let Some(failed) = failed {
            let _ = session.rollback().await;
            return Err(rolled_back(failed));
        }

        session.commit().await?;

        for callback in self.scope.take_callbacks() {
            callback().await;
        }

        Ok(())
    }

    /// Undo what the transaction did.
    ///
    /// # Errors
    ///
    /// The error of the database, as a connection that was lost.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    ///
    /// trx.rollback().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn rollback(self) -> Result<(), DatabaseError> {
        let mut slot = self.scope.slot.lock().await;

        // A savepoint of the transaction of a test.
        if slot.parent.is_some() {
            return end_savepoint(&mut slot, false).await;
        }

        let session = slot.session.take().ok_or_else(gone)?;

        drop(slot);
        session.rollback().await
    }
}

/// Runs a function in a transaction, from `Database::transaction()`. `.await` runs it.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::{Database, DatabaseError, Isolation};
///
/// # async fn example() -> Result<(), DatabaseError> {
/// Database::transaction(async || {
///     Database::raw("UPDATE accounts SET balance = balance - 10 WHERE id = ?").bind(1).execute().await?;
///     Database::raw("UPDATE accounts SET balance = balance + 10 WHERE id = ?").bind(2).execute().await?;
///
///     Ok::<(), DatabaseError>(())
/// })
/// .isolation(Isolation::Serializable)
/// .attempts(3)
/// .await?;
/// # Ok(())
/// # }
/// ```
#[must_use = "a transaction does nothing until it is awaited"]
pub struct InTransaction<'a, F> {
    connection: Result<Connection, DatabaseError>,
    function: F,
    options: TransactionOptions,
    attempts: u32,
    // The function may borrow what lives `'a`, as `&self` of a service.
    borrow: std::marker::PhantomData<&'a ()>,
}

impl<F> std::fmt::Debug for InTransaction<'_, F> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InTransaction")
            .field("options", &self.options)
            .field("attempts", &self.attempts)
            .finish_non_exhaustive()
    }
}

impl<F> InTransaction<'_, F> {
    pub(crate) fn new(connection: Result<Connection, DatabaseError>, function: F) -> Self {
        Self {
            connection,
            function,
            options: TransactionOptions::default(),
            attempts: 1,
            borrow: std::marker::PhantomData,
        }
    }

    /// Run the function again, up to this many times in all, when the database ends the
    /// transaction for a deadlock or a conflict of serialization. Each time starts from
    /// zero, so the function must do the same work again.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::{Database, DatabaseError};
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// Database::transaction(async || Ok::<(), DatabaseError>(())).attempts(3).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn attempts(mut self, attempts: u32) -> Self {
        self.attempts = attempts.max(1);
        self
    }

    /// The isolation of the transaction. A nested transaction keeps the one of its parent.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::{Database, DatabaseError, Isolation};
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// Database::transaction(async || Ok::<(), DatabaseError>(()))
    ///     .isolation(Isolation::RepeatableRead)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn isolation(mut self, isolation: Isolation) -> Self {
        self.options = self.options.isolation(isolation);
        self
    }

    /// The transaction only reads: a write fails.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::{Database, DatabaseError};
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let users = Database::transaction(async || Database::raw("SELECT * FROM users").fetch_all().await)
    ///     .read_only()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn read_only(mut self) -> Self {
        self.options = self.options.read_only();
        self
    }
}

impl<'a, T, E, F, Fut> IntoFuture for InTransaction<'a, F>
where
    T: Send + 'a,
    E: From<DatabaseError> + Send + 'a,
    F: FnMut() -> Fut + Send + 'a,
    Fut: Future<Output = Result<T, E>> + Send + 'a,
{
    type Output = Result<T, E>;
    type IntoFuture = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let connection = self.connection?;

            run(&connection, self.options, self.attempts, self.function).await
        })
    }
}
