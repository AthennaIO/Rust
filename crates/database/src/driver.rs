use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::panic::Location;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, PoisonError, RwLock};
use std::time::Duration;

use athenna_common::__private::with_exposed_secrets;
use athenna_config::Config;

use crate::transaction::TransactionOptions;
use crate::{Connection, ConnectionConfig, DatabaseConfig, DatabaseError, Record, Value};

/// One query and its values, as a driver receives it.
///
/// The text is the one the project wrote: `?` is a value and `??` a name, and
/// a text with `$1` keeps its own numbers. The driver writes the placeholders of its
/// database.
///
/// # Examples
///
/// ```
/// use athenna_database::{Statement, Value};
///
/// let statement = Statement::new("SELECT * FROM users WHERE id = ?", vec![Value::Int(7)]);
///
/// assert_eq!(statement.sql(), "SELECT * FROM users WHERE id = ?");
/// assert_eq!(statement.values(), [Value::Int(7)]);
/// ```
#[derive(Clone, PartialEq)]
pub struct Statement {
    sql: String,
    values: Vec<Value>,
    /// Where the application wrote it, for the log of queries.
    place: Option<&'static Location<'static>>,
    /// It reads from the primary even when it is a read, as the helpers of the schema do.
    primary: bool,
    /// In a transaction, it runs in a savepoint: its failure leaves the transaction as it
    /// was, as a value of a client that the database refuses.
    guarded: bool,
    /// The most time that the database may take to run it, from `.timeout()`.
    timeout: Option<Duration>,
}

impl Statement {
    /// A query and its values.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Statement;
    ///
    /// let statement = Statement::new("SELECT 1", Vec::new());
    ///
    /// assert!(statement.values().is_empty());
    /// ```
    pub fn new(sql: impl Into<String>, values: Vec<Value>) -> Self {
        Self {
            sql: sql.into(),
            values,
            place: None,
            primary: false,
            guarded: false,
            timeout: None,
        }
    }

    /// The statement, written by the application at that place.
    pub(crate) fn at(mut self, place: &'static Location<'static>) -> Self {
        self.place = Some(place);
        self
    }

    /// Where the application wrote it.
    pub(crate) fn place(&self) -> Option<&'static Location<'static>> {
        self.place
    }

    /// The statement, answered by the primary even when it is a read: a replica may not
    /// have a table or a database that was just created.
    pub(crate) fn on_primary(mut self) -> Self {
        self.primary = true;
        self
    }

    /// Whether only the primary answers it.
    pub(crate) fn is_on_primary(&self) -> bool {
        self.primary
    }

    /// Run it in a savepoint of the transaction, so its failure never ends the transaction.
    pub(crate) fn guarded(mut self) -> Self {
        self.guarded = true;
        self
    }

    /// Whether a transaction runs it in a savepoint.
    pub(crate) fn is_guarded(&self) -> bool {
        self.guarded
    }

    /// Limit the time that the database may take to run it.
    pub(crate) fn limited(mut self, timeout: Option<Duration>) -> Self {
        self.timeout = timeout;
        self
    }

    /// The most time that the database may take to run it, from `.timeout()` of the query. A
    /// driver of the project limits the statement to it itself, or refuses it: Athenna never
    /// checks it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    /// use std::time::Duration;
    ///
    /// let statement = Database::table("users").timeout(Duration::from_secs(5)).to_sql()?;
    ///
    /// assert_eq!(statement.timeout(), Some(Duration::from_secs(5)));
    /// # Ok::<(), DatabaseError>(())
    /// ```
    pub fn timeout(&self) -> Option<Duration> {
        self.timeout
    }

    /// The text of the query.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Statement;
    ///
    /// assert_eq!(Statement::new("SELECT 1", Vec::new()).sql(), "SELECT 1");
    /// ```
    pub fn sql(&self) -> &str {
        &self.sql
    }

    /// The values, in the order of their placeholders.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::{Statement, Value};
    ///
    /// let statement = Statement::new("SELECT ?", vec![Value::Text("Ana".into())]);
    ///
    /// assert_eq!(statement.values(), [Value::Text("Ana".into())]);
    /// ```
    pub fn values(&self) -> &[Value] {
        &self.values
    }

    /// The text and the values, to own them.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::{Statement, Value};
    ///
    /// let (sql, values) = Statement::new("SELECT ?", vec![Value::Int(1)]).into_parts();
    ///
    /// assert_eq!((sql.as_str(), values.len()), ("SELECT ?", 1));
    /// ```
    pub fn into_parts(self) -> (String, Vec<Value>) {
        (self.sql, self.values)
    }
}

impl std::fmt::Debug for Statement {
    /// The text and how many values, never the values: they may be personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Statement")
            .field("sql", &self.sql)
            .field("values", &self.values.len())
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// What a database can do, so Athenna knows what to ask of a driver.
///
/// # Examples
///
/// ```
/// use athenna_database::Capabilities;
///
/// let capabilities = Capabilities {
///     savepoints: true,
///     ..Capabilities::default()
/// };
///
/// assert!(!capabilities.returning);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// `INSERT .. RETURNING`.
    pub returning: bool,
    /// A list bound to one placeholder, as `= ANY(?)`.
    pub array_binds: bool,
    /// `CREATE TABLE` and the other changes of tables inside a transaction.
    pub transactional_ddl: bool,
    /// Savepoints, for nested transactions.
    pub savepoints: bool,
    /// Locks by name, as `Database::lock()`.
    pub advisory_locks: bool,
    /// `FOR UPDATE SKIP LOCKED`.
    pub skip_locked: bool,
    /// Columns of JSON that queries can read inside.
    pub json: bool,
    /// Search of text with an index.
    pub full_text: bool,
    /// `INSERT .. ON CONFLICT`.
    pub upsert: bool,
    /// The database says the type of each placeholder, so a text works for a `uuid`.
    pub infers_parameter_types: bool,
}

impl Capabilities {
    /// What every capability of PostgreSQL is.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Capabilities;
    ///
    /// assert!(Capabilities::all().savepoints);
    /// ```
    pub fn all() -> Self {
        Self {
            returning: true,
            array_binds: true,
            transactional_ddl: true,
            savepoints: true,
            advisory_locks: true,
            skip_locked: true,
            json: true,
            full_text: true,
            upsert: true,
            infers_parameter_types: true,
        }
    }
}

/// A question about the database itself, which a driver answers with a statement.
///
/// A statement of `HasDatabase` or `HasTable` returns one row with one `bool`; the one of
/// `GetDatabases` or `GetTables` one row for each name, with the name in its first column;
/// the one of `GetCurrentDatabase` one row with the name. The others return nothing.
///
/// # Examples
///
/// ```
/// use athenna_database::Helper;
///
/// let helper = Helper::HasTable("users".into());
///
/// assert_eq!(helper, Helper::HasTable("users".into()));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Helper {
    /// The names of the databases of the server.
    GetDatabases,
    /// The name of the database of the connection.
    GetCurrentDatabase,
    /// Whether a database exists.
    HasDatabase(String),
    /// Create a database. Athenna asks `HasDatabase` first.
    CreateDatabase(String),
    /// Drop a database when it exists.
    DropDatabase(String),
    /// The tables of the database.
    GetTables,
    /// Whether a table exists.
    HasTable(String),
    /// Drop a table when it exists.
    DropTable(String),
    /// Delete every row of a table.
    Truncate(String),
}

/// A database, as PostgreSQL: what [`DriverFactory::create_driver()`] receives.
///
/// Athenna finds the transaction of each query, logs it and turns its errors into
/// exceptions; the driver keeps the connections and runs the statements.
///
/// # Examples
///
/// ```
/// use athenna_database::{Driver, DatabaseError, NoTransactions, Record, Statement};
///
/// struct Answers;
///
/// impl Driver for Answers {
///     type Session = NoTransactions;
///
///     async fn fetch(&self, _statement: Statement) -> Result<Vec<Record>, DatabaseError> {
///         Ok(vec![Record::from_json(serde_json::json!({ "answer": 42 }))?])
///     }
///
///     async fn execute(&self, _statement: Statement) -> Result<u64, DatabaseError> {
///         Ok(0)
///     }
/// }
/// ```
pub trait Driver: Send + Sync + 'static {
    /// A transaction of this driver. A driver without transactions uses
    /// [`NoTransactions`].
    type Session: Session;

    /// What the database can do.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::{Capabilities, Driver, NoTransactions, Statement};
    /// # use athenna_database::{DatabaseError, Record};
    ///
    /// struct Answers;
    ///
    /// impl Driver for Answers {
    ///     type Session = NoTransactions;
    ///
    ///     fn capabilities(&self) -> Capabilities {
    ///         Capabilities { returning: true, ..Capabilities::default() }
    ///     }
    /// #   async fn fetch(&self, _: Statement) -> Result<Vec<Record>, DatabaseError> { Ok(Vec::new()) }
    /// #   async fn execute(&self, _: Statement) -> Result<u64, DatabaseError> { Ok(0) }
    /// }
    /// ```
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    /// Open the connections now, instead of on the first query.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::connection("postgres")?.connect().await?;
    /// # Ok(())
    /// # }
    /// ```
    fn connect(&self) -> impl Future<Output = Result<(), DatabaseError>> + Send {
        async { Ok(()) }
    }

    /// Whether the connections are open.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Database;
    ///
    /// assert!(!Database::connection("postgres")?.is_connected());
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    fn is_connected(&self) -> bool {
        true
    }

    /// Close the connections. The next query opens them again.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::connection("postgres")?.close().await?;
    /// # Ok(())
    /// # }
    /// ```
    fn close(&self) -> impl Future<Output = Result<(), DatabaseError>> + Send {
        async { Ok(()) }
    }

    /// Run a statement that returns rows.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let users = Database::raw("SELECT * FROM users").fetch_all().await?;
    /// # Ok(())
    /// # }
    /// ```
    fn fetch(
        &self,
        statement: Statement,
    ) -> impl Future<Output = Result<Vec<Record>, DatabaseError>> + Send;

    /// Run a statement and return how many rows it changed.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let deleted = Database::raw("DELETE FROM sessions").execute().await?;
    /// # Ok(())
    /// # }
    /// ```
    fn execute(
        &self,
        statement: Statement,
    ) -> impl Future<Output = Result<u64, DatabaseError>> + Send;

    /// Run a read that a replica may answer, of `.read([..])`. Without replicas, the
    /// primary answers it, through `fetch()`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let users = Database::raw("SELECT * FROM users").fetch_all().await?; // a replica answers
    /// # Ok(())
    /// # }
    /// ```
    fn read(
        &self,
        statement: Statement,
    ) -> impl Future<Output = Result<Vec<Record>, DatabaseError>> + Send {
        self.fetch(statement)
    }

    /// Start a transaction, on a connection of its own.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    /// # Ok(())
    /// # }
    /// ```
    fn begin(
        &self,
        options: TransactionOptions,
    ) -> impl Future<Output = Result<Self::Session, DatabaseError>> + Send {
        let _ = options;
        async {
            Err(DatabaseError::NotSupported {
                driver: String::new(),
                method: "begin",
            })
        }
    }

    /// The statement that answers a question about the database, as whether a table
    /// exists.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::NotSupported`] when the driver has no such helper.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let exists = Database::has_table("users").await?;
    /// # Ok(())
    /// # }
    /// ```
    fn helper(&self, helper: Helper) -> Result<Statement, DatabaseError> {
        let _ = helper;
        Err(DatabaseError::NotSupported {
            driver: String::new(),
            method: "helper",
        })
    }
}

/// A transaction of a driver: one connection, held until the commit or the rollback.
///
/// Dropped without either, it must roll back.
///
/// # Examples
///
/// ```
/// use athenna_database::{DatabaseError, Record, Session, Statement};
///
/// struct Memory;
///
/// impl Session for Memory {
///     async fn fetch(&mut self, _statement: Statement) -> Result<Vec<Record>, DatabaseError> {
///         Ok(Vec::new())
///     }
///
///     async fn execute(&mut self, _statement: Statement) -> Result<u64, DatabaseError> {
///         Ok(0)
///     }
///
///     async fn commit(self) -> Result<(), DatabaseError> {
///         Ok(())
///     }
///
///     async fn rollback(self) -> Result<(), DatabaseError> {
///         Ok(())
///     }
/// }
/// ```
pub trait Session: Send + 'static {
    /// Run a statement that returns rows.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    /// let users = trx.raw("SELECT * FROM users").fetch_all().await?;
    /// # Ok(())
    /// # }
    /// ```
    fn fetch(
        &mut self,
        statement: Statement,
    ) -> impl Future<Output = Result<Vec<Record>, DatabaseError>> + Send;

    /// Run a statement and return how many rows it changed.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    /// trx.raw("DELETE FROM sessions").execute().await?;
    /// # Ok(())
    /// # }
    /// ```
    fn execute(
        &mut self,
        statement: Statement,
    ) -> impl Future<Output = Result<u64, DatabaseError>> + Send;

    /// Start a savepoint with the name, for a nested transaction.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// // A nested `Database::transaction()` is a savepoint.
    /// Database::transaction(async || Database::transaction(async || Ok(())).await).await?;
    /// # Ok(())
    /// # }
    /// ```
    fn savepoint(&mut self, name: &str) -> impl Future<Output = Result<(), DatabaseError>> + Send {
        let statement = Statement::new(format!("SAVEPOINT {name}"), Vec::new());

        async move { self.execute(statement).await.map(drop) }
    }

    /// Keep what was done since the savepoint.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::transaction(async || Database::transaction(async || Ok(())).await).await?;
    /// # Ok(())
    /// # }
    /// ```
    fn release(&mut self, name: &str) -> impl Future<Output = Result<(), DatabaseError>> + Send {
        let statement = Statement::new(format!("RELEASE SAVEPOINT {name}"), Vec::new());

        async move { self.execute(statement).await.map(drop) }
    }

    /// Undo what was done since the savepoint.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::{Database, DatabaseError};
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let undone = Database::transaction(async || {
    ///     Database::transaction(async || -> Result<(), DatabaseError> {
    ///         Err(DatabaseError::NotFoundData { connection: "postgres".into() })
    ///     })
    ///     .await
    /// })
    /// .await;
    /// # Ok(())
    /// # }
    /// ```
    fn rollback_to(
        &mut self,
        name: &str,
    ) -> impl Future<Output = Result<(), DatabaseError>> + Send {
        let statement = Statement::new(format!("ROLLBACK TO SAVEPOINT {name}"), Vec::new());

        async move { self.execute(statement).await.map(drop) }
    }

    /// Keep what the transaction did.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    /// trx.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    fn commit(self) -> impl Future<Output = Result<(), DatabaseError>> + Send;

    /// Undo what the transaction did.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    /// trx.rollback().await?;
    /// # Ok(())
    /// # }
    /// ```
    fn rollback(self) -> impl Future<Output = Result<(), DatabaseError>> + Send;
}

/// The [`Session`] of a driver without transactions: it is never created, since
/// [`Driver::begin()`] fails by default.
///
/// # Examples
///
/// ```
/// use athenna_database::{Driver, NoTransactions};
/// # use athenna_database::{DatabaseError, Record, Statement};
///
/// struct Answers;
///
/// impl Driver for Answers {
///     type Session = NoTransactions;
/// #   async fn fetch(&self, _: Statement) -> Result<Vec<Record>, DatabaseError> { Ok(Vec::new()) }
/// #   async fn execute(&self, _: Statement) -> Result<u64, DatabaseError> { Ok(0) }
/// }
/// ```
#[derive(Debug)]
pub enum NoTransactions {}

impl Session for NoTransactions {
    async fn fetch(&mut self, _statement: Statement) -> Result<Vec<Record>, DatabaseError> {
        match *self {}
    }

    async fn execute(&mut self, _statement: Statement) -> Result<u64, DatabaseError> {
        match *self {}
    }

    async fn commit(self) -> Result<(), DatabaseError> {
        match self {}
    }

    async fn rollback(self) -> Result<(), DatabaseError> {
        match self {}
    }
}

pub(crate) type Run<'a, T> = Pin<Box<dyn Future<Output = Result<T, DatabaseError>> + Send + 'a>>;

/// [`Session`] without its type, so a transaction holds the one of any driver.
pub(crate) trait DynSession: Send {
    fn fetch(&mut self, statement: Statement) -> Run<'_, Vec<Record>>;
    fn execute(&mut self, statement: Statement) -> Run<'_, u64>;
    fn savepoint<'a>(&'a mut self, name: &'a str) -> Run<'a, ()>;
    fn release<'a>(&'a mut self, name: &'a str) -> Run<'a, ()>;
    fn rollback_to<'a>(&'a mut self, name: &'a str) -> Run<'a, ()>;
    fn commit(self: Box<Self>) -> Run<'static, ()>;
    fn rollback(self: Box<Self>) -> Run<'static, ()>;
}

impl<S: Session> DynSession for S {
    fn fetch(&mut self, statement: Statement) -> Run<'_, Vec<Record>> {
        Box::pin(Session::fetch(self, statement))
    }

    fn execute(&mut self, statement: Statement) -> Run<'_, u64> {
        Box::pin(Session::execute(self, statement))
    }

    fn savepoint<'a>(&'a mut self, name: &'a str) -> Run<'a, ()> {
        Box::pin(Session::savepoint(self, name))
    }

    fn release<'a>(&'a mut self, name: &'a str) -> Run<'a, ()> {
        Box::pin(Session::release(self, name))
    }

    fn rollback_to<'a>(&'a mut self, name: &'a str) -> Run<'a, ()> {
        Box::pin(Session::rollback_to(self, name))
    }

    fn commit(self: Box<Self>) -> Run<'static, ()> {
        Box::pin(Session::commit(*self))
    }

    fn rollback(self: Box<Self>) -> Run<'static, ()> {
        Box::pin(Session::rollback(*self))
    }
}

/// [`Driver`] without its type, so the connections of every driver live in one map.
pub(crate) trait DynDriver: Send + Sync {
    fn capabilities(&self) -> Capabilities;
    fn connect(&self) -> Run<'_, ()>;
    fn is_connected(&self) -> bool;
    fn close(&self) -> Run<'_, ()>;
    fn fetch(&self, statement: Statement) -> Run<'_, Vec<Record>>;
    fn execute(&self, statement: Statement) -> Run<'_, u64>;
    fn read(&self, statement: Statement) -> Run<'_, Vec<Record>>;
    fn begin(&self, options: TransactionOptions) -> Run<'_, Box<dyn DynSession>>;
    fn helper(&self, helper: Helper) -> Result<Statement, DatabaseError>;
    fn as_any(&self) -> &dyn Any;
}

impl<D: Driver> DynDriver for D {
    fn capabilities(&self) -> Capabilities {
        Driver::capabilities(self)
    }

    fn connect(&self) -> Run<'_, ()> {
        Box::pin(Driver::connect(self))
    }

    fn is_connected(&self) -> bool {
        Driver::is_connected(self)
    }

    fn close(&self) -> Run<'_, ()> {
        Box::pin(Driver::close(self))
    }

    fn fetch(&self, statement: Statement) -> Run<'_, Vec<Record>> {
        Box::pin(Driver::fetch(self, statement))
    }

    fn execute(&self, statement: Statement) -> Run<'_, u64> {
        Box::pin(Driver::execute(self, statement))
    }

    fn read(&self, statement: Statement) -> Run<'_, Vec<Record>> {
        Box::pin(Driver::read(self, statement))
    }

    fn begin(&self, options: TransactionOptions) -> Run<'_, Box<dyn DynSession>> {
        Box::pin(async move {
            let session = Driver::begin(self, options).await?;

            Ok(Box::new(session) as Box<dyn DynSession>)
        })
    }

    fn helper(&self, helper: Helper) -> Result<Statement, DatabaseError> {
        Driver::helper(self, helper)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

type Maker =
    Arc<dyn Fn(&str, &ConnectionConfig) -> Result<Arc<dyn DynDriver>, DatabaseError> + Send + Sync>;

/// The drivers, by name.
static DRIVERS: LazyLock<RwLock<BTreeMap<String, Maker>>> = LazyLock::new(|| {
    #[allow(unused_mut)]
    let mut drivers = BTreeMap::new();

    #[cfg(feature = "postgres")]
    drivers.insert(
        "postgres".to_string(),
        maker(crate::drivers::PostgresDriver::new),
    );

    RwLock::new(drivers)
});

/// The drivers already built, by the name of their connection and their options, so a
/// connection keeps its pool while its options stay the same.
static BUILT: LazyLock<RwLock<HashMap<String, Arc<dyn DynDriver>>>> =
    LazyLock::new(Default::default);

/// The most drivers kept. Tests that change the options often build more.
const BUILT_LIMIT: usize = 64;

/// Changes with `DriverFactory::clear_cache()`, so the connections kept are built again.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The connections kept for a version of the configuration.
#[derive(Default)]
struct Kept {
    version: u64,
    generation: u64,
    connections: HashMap<String, Connection>,
}

static KEPT: LazyLock<RwLock<Kept>> = LazyLock::new(Default::default);

fn maker<D: Driver>(
    make: impl Fn(&str, &ConnectionConfig) -> Result<D, DatabaseError> + Send + Sync + 'static,
) -> Maker {
    Arc::new(
        move |connection, config| Ok(Arc::new(make(connection, config)?) as Arc<dyn DynDriver>),
    )
}

/// Creates the driver of each connection, and receives the drivers of the project.
///
/// # Examples
///
/// ```
/// use athenna_database::DriverFactory;
///
/// let drivers = DriverFactory::available_drivers();
/// ```
#[derive(Debug, Clone, Copy)]
pub struct DriverFactory;

impl DriverFactory {
    /// The names of the drivers, as `postgres` with its feature.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::DriverFactory;
    ///
    /// for driver in DriverFactory::available_drivers() {
    ///     println!("{driver}");
    /// }
    /// ```
    pub fn available_drivers() -> Vec<String> {
        DRIVERS
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    /// The names of the connections of the configuration.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::DriverFactory;
    ///
    /// assert!(DriverFactory::available_connections().contains(&"postgres".to_string()));
    /// ```
    pub fn available_connections() -> Vec<String> {
        Config::get::<DatabaseConfig>()
            .connections
            .keys()
            .cloned()
            .collect()
    }

    /// Add a driver, or replace one, by name. A connection whose `driver` is this name
    /// uses it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::{DriverFactory, DatabaseError, NoTransactions, Driver, Record, Statement};
    ///
    /// struct Answers;
    ///
    /// impl Driver for Answers {
    ///     type Session = NoTransactions;
    ///
    ///     async fn fetch(&self, _statement: Statement) -> Result<Vec<Record>, DatabaseError> {
    ///         Ok(Vec::new())
    ///     }
    ///
    ///     async fn execute(&self, _statement: Statement) -> Result<u64, DatabaseError> {
    ///         Ok(0)
    ///     }
    /// }
    ///
    /// DriverFactory::create_driver("answers", |_connection, _config| Ok(Answers));
    ///
    /// assert!(DriverFactory::available_drivers().contains(&"answers".to_string()));
    /// ```
    pub fn create_driver<D: Driver>(
        name: impl Into<String>,
        make: impl Fn(&str, &ConnectionConfig) -> Result<D, DatabaseError> + Send + Sync + 'static,
    ) {
        DRIVERS
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.into(), maker(make));
        Self::clear_cache();
    }

    /// Forget the drivers already built, so the next query builds them again with the
    /// configuration of now. It does not close their connections: see
    /// `Database::close_all()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::DriverFactory;
    ///
    /// DriverFactory::clear_cache();
    /// ```
    pub fn clear_cache() {
        BUILT
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }

    /// The connection of the configuration with the name, `default` for the one of
    /// `DB_CONNECTION`. It is kept while the configuration stays the same, so a query does
    /// not read the options again.
    pub(crate) fn fabricate(name: &str) -> Result<Connection, DatabaseError> {
        let version = athenna_config::__private::version();
        let generation = GENERATION.load(Ordering::Acquire);

        {
            let kept = KEPT.read().unwrap_or_else(PoisonError::into_inner);

            if kept.version == version
                && kept.generation == generation
                && let Some(connection) = kept.connections.get(name)
            {
                return Ok(connection.clone());
            }
        }

        let database = Config::get::<DatabaseConfig>();
        let connection = match name {
            "default" => database.default.as_str(),
            name => name,
        };
        let config =
            database
                .connections
                .get(connection)
                .ok_or_else(|| DatabaseError::NotConfigured {
                    connection: connection.into(),
                })?;
        // Under a test, the connection may go to a copy of its database, or refuse.
        let (test, copy) = crate::testing::of(connection);
        let mut config = config.clone();

        config.test_database = copy;

        let built = Connection::new(
            connection,
            Self::fabricate_with(connection, &config)?,
            config,
            test,
        );
        let mut kept = KEPT.write().unwrap_or_else(PoisonError::into_inner);

        if kept.version != version
            || kept.generation != generation
            || kept.connections.len() >= BUILT_LIMIT
        {
            *kept = Kept {
                version,
                generation,
                connections: HashMap::new(),
            };
        }

        kept.connections.insert(name.to_string(), built.clone());
        Ok(built)
    }

    /// The driver of a connection with these options, built once while they stay the
    /// same.
    pub(crate) fn fabricate_with(
        connection: &str,
        config: &ConnectionConfig,
    ) -> Result<Arc<dyn DynDriver>, DatabaseError> {
        let options = with_exposed_secrets(|| serde_json::to_string(config)).unwrap_or_default();
        let key = format!("{connection}\n{options}\n{:?}", config.test_database);
        let built = BUILT
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned();

        if let Some(driver) = built {
            return Ok(driver);
        }

        let make = DRIVERS
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&config.driver)
            .cloned()
            .ok_or_else(|| DatabaseError::DriverNotFound {
                driver: config.driver.clone(),
            })?;
        let driver = make(connection, config)?;
        let mut built = BUILT.write().unwrap_or_else(PoisonError::into_inner);

        if built.len() >= BUILT_LIMIT {
            built.clear();
        }

        // Two tasks may build the same driver at once: the first one kept is the one used.
        Ok(built.entry(key).or_insert(driver).clone())
    }

    /// Every driver built, to close their connections.
    pub(crate) fn built() -> Vec<Arc<dyn DynDriver>> {
        BUILT
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }
}
