use std::fmt;
use std::future::Future;
use std::panic::Location;
use std::sync::Arc;
use std::time::Instant;

use crate::driver::{DynDriver, DynSession};
use crate::listen::{self, QueryExecuted};
use crate::raw::Target;
use crate::sticky;
use crate::testing::{self, Test};
use crate::transaction::{self, InTransaction, Scope, Transaction, TransactionOptions};
use crate::{
    Capabilities, ConnectionConfig, DatabaseError, DriverFactory, Helper, InLock, QueryBuilder,
    Raw, RawSql, Record, Statement,
};

/// One connection of `database.connections`, from [`Database::connection()`]: its queries,
/// its transactions and the questions about its database. It is cheap to clone.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::Database;
///
/// # async fn example() -> Result<(), athenna_database::DatabaseError> {
/// let reports = Database::connection("reports")?;
/// let total: i64 = reports.raw("SELECT count(*) FROM orders").scalar().await?;
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Connection {
    name: Arc<str>,
    driver: Arc<dyn DynDriver>,
    config: Arc<ConnectionConfig>,
    test: Test,
}

/// A statement that runs, for the log of queries: its SQL only when something reads it.
struct Watch {
    sql: Option<String>,
    place: Option<&'static Location<'static>>,
    started: Instant,
}

impl fmt::Debug for Connection {
    /// The name and the driver, never the options: they have the password.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Connection")
            .field("name", &self.name)
            .field("driver", &self.config.driver)
            .finish()
    }
}

impl Connection {
    pub(crate) fn new(
        name: &str,
        driver: Arc<dyn DynDriver>,
        config: ConnectionConfig,
        test: Test,
    ) -> Self {
        Self {
            name: name.into(),
            driver,
            config: Arc::new(config),
            test,
        }
    }

    /// The name of the connection, as `postgres`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Database;
    ///
    /// assert_eq!(Database::connection("postgres")?.name(), "postgres");
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The options of the connection.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Database;
    ///
    /// assert_eq!(Database::connection("postgres")?.config().driver, "postgres");
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    pub fn config(&self) -> &ConnectionConfig {
        &self.config
    }

    /// What the database of the connection can do.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Database;
    ///
    /// let savepoints = Database::connection("postgres")?.capabilities().savepoints;
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    pub fn capabilities(&self) -> Capabilities {
        self.driver.capabilities()
    }

    /// The driver of the connection, as `PostgresDriver`, for the packages of Athenna.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::{Database, PostgresDriver};
    ///
    /// assert!(Database::connection("postgres")?.driver::<PostgresDriver>().is_some());
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    #[doc(hidden)]
    pub fn driver<D: 'static>(&self) -> Option<&D> {
        self.driver.as_any().downcast_ref()
    }

    /// A query of SQL on this connection. See [`Database::raw()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let rows = Database::connection("reports")?.raw("SELECT * FROM orders").fetch_all().await?;
    /// # Ok(())
    /// # }
    /// ```
    #[track_caller]
    pub fn raw(&self, sql: impl Into<RawSql>) -> Raw {
        Raw::new(Target::Connection(Ok(self.clone())), sql.into())
    }

    /// A query of a table on this connection. See [`Database::table()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let orders = Database::connection("reports")?.table("orders").find_many().await?;
    /// # Ok(())
    /// # }
    /// ```
    #[track_caller]
    pub fn table(&self, table: impl Into<String>) -> QueryBuilder {
        QueryBuilder::new(
            Target::Connection(Ok(self.clone())),
            table.into(),
            Location::caller(),
        )
    }

    /// Open the connections now, instead of on the first query, to fail early when the
    /// database is down.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::NotConnected`] when the database does not answer.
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
    pub async fn connect(&self) -> Result<(), DatabaseError> {
        self.driver
            .connect()
            .await
            .map_err(|error| self.named(error))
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
    pub fn is_connected(&self) -> bool {
        self.driver.is_connected()
    }

    /// Close the connections. The next query opens them again.
    ///
    /// # Errors
    ///
    /// The error of the driver.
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
    pub async fn close(&self) -> Result<(), DatabaseError> {
        // The pool waits for the connection that the transaction of a test holds.
        #[cfg(feature = "testing")]
        crate::testing::forget(Some(&self.name));

        self.driver.close().await.map_err(|error| self.named(error))
    }

    /// Run the function in a transaction of this connection. See
    /// [`Database::transaction()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::{Database, DatabaseError};
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let reports = Database::connection("reports")?;
    ///
    /// reports
    ///     .transaction(async || reports.raw("DELETE FROM drafts").execute().await)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn transaction<'a, T, E, F, Fut>(&self, function: F) -> InTransaction<'a, F>
    where
        F: FnMut() -> Fut + Send + 'a,
        Fut: Future<Output = Result<T, E>> + Send + 'a,
        E: From<DatabaseError>,
    {
        InTransaction::new(Ok(self.clone()), function)
    }

    /// Open a transaction of this connection. See [`Database::start_transaction()`].
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::connection("reports")?.start_transaction().await?;
    ///
    /// trx.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn start_transaction(&self) -> Result<Transaction, DatabaseError> {
        Transaction::begin(self.clone(), TransactionOptions::default()).await
    }

    /// Run the function while holding the lock of this name in the database of this
    /// connection. See [`Database::lock()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::{Database, DatabaseError};
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let reports = Database::connection("reports")?;
    ///
    /// reports
    ///     .lock("reports:daily", async || reports.raw("REFRESH MATERIALIZED VIEW daily").execute().await)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn lock<'a, T, E, F, Fut>(&self, key: impl Into<String>, function: F) -> InLock<'a, F>
    where
        F: FnOnce() -> Fut + Send + 'a,
        Fut: Future<Output = Result<T, E>> + Send + 'a,
        E: From<DatabaseError>,
    {
        InLock::new(Ok(self.clone()), key.into(), function)
    }

    /// Run the function after the commit of the transaction of this connection around
    /// this task, or now when there is none. See [`Database::after_commit()`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::connection("reports")?
    ///     .after_commit(|| async { println!("Saved") })
    ///     .await;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn after_commit<F, Fut>(&self, function: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        transaction::after_commit(
            &self.name,
            Box::new(move || Box::pin(function()) as std::pin::Pin<Box<_>>),
        )
        .await;
    }

    /// The names of the databases of the server.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let databases = Database::connection("postgres")?.get_databases().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_databases(&self) -> Result<Vec<String>, DatabaseError> {
        self.names(Helper::GetDatabases).await
    }

    /// The name of the database of the connection.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let database = Database::connection("postgres")?.get_current_database().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_current_database(&self) -> Result<String, DatabaseError> {
        self.names(Helper::GetCurrentDatabase)
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| DatabaseError::NotFoundData {
                connection: self.name.to_string(),
            })
    }

    /// Whether the database exists in the server.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let exists = Database::connection("postgres")?.has_database("reports").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn has_database(&self, database: &str) -> Result<bool, DatabaseError> {
        self.answer(Helper::HasDatabase(database.into())).await
    }

    /// Create the database when it does not exist.
    ///
    /// # Errors
    ///
    /// The error of the database, as a user without the right to create one.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::connection("postgres")?.create_database("reports").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn create_database(&self, database: &str) -> Result<(), DatabaseError> {
        if self.has_database(database).await? {
            return Ok(());
        }

        self.run(Helper::CreateDatabase(database.into())).await
    }

    /// Drop the database when it exists.
    ///
    /// # Errors
    ///
    /// The error of the database, as a database that has connections open.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::connection("postgres")?.drop_database("reports").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn drop_database(&self, database: &str) -> Result<(), DatabaseError> {
        self.run(Helper::DropDatabase(database.into())).await
    }

    /// The names of the tables of the database.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let tables = Database::connection("postgres")?.get_tables().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_tables(&self) -> Result<Vec<String>, DatabaseError> {
        self.names(Helper::GetTables).await
    }

    /// Whether the table exists.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let exists = Database::connection("postgres")?.has_table("users").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn has_table(&self, table: &str) -> Result<bool, DatabaseError> {
        self.answer(Helper::HasTable(table.into())).await
    }

    /// Drop the table when it exists.
    ///
    /// # Errors
    ///
    /// The error of the database, as a table that others point to.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::connection("postgres")?.drop_table("drafts").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn drop_table(&self, table: &str) -> Result<(), DatabaseError> {
        self.run(Helper::DropTable(table.into())).await
    }

    /// Delete every row of the table, and of the tables that point to it.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::connection("postgres")?.truncate("sessions").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn truncate(&self, table: &str) -> Result<(), DatabaseError> {
        self.run(Helper::Truncate(table.into())).await
    }

    /// The statement of a helper of the driver.
    pub(crate) fn helper(&self, helper: Helper) -> Result<Statement, DatabaseError> {
        self.driver
            .helper(helper)
            .map(Statement::on_primary)
            .map_err(|error| self.named(error))
    }

    /// The first column of each row of a helper, as text.
    async fn names(&self, helper: Helper) -> Result<Vec<String>, DatabaseError> {
        let statement = self.helper(helper)?;

        self.fetch(statement)
            .await?
            .iter()
            .map(|record| {
                let column = record.columns().next().unwrap_or_default().to_string();

                record.get::<String>(&column)
            })
            .collect()
    }

    /// The `bool` of the first column of the first row of a helper.
    async fn answer(&self, helper: Helper) -> Result<bool, DatabaseError> {
        let statement = self.helper(helper)?;
        let records = self.fetch(statement).await?;

        match records.first() {
            Some(record) => {
                let column = record.columns().next().unwrap_or_default().to_string();

                record.get::<bool>(&column)
            }
            None => Ok(false),
        }
    }

    /// Run a helper that returns nothing.
    async fn run(&self, helper: Helper) -> Result<(), DatabaseError> {
        let statement = self.helper(helper)?;

        self.execute(statement).await.map(drop)
    }

    /// A new transaction of the driver.
    pub(crate) async fn begin(
        &self,
        options: TransactionOptions,
    ) -> Result<Box<dyn DynSession>, DatabaseError> {
        if self.test.refused {
            return Err(testing::refused(&self.name));
        }

        self.wrote();
        self.driver
            .begin(options)
            .await
            .map_err(|error| self.named(error))
    }

    /// The transaction of the test of this process, where the statements go when no
    /// transaction of the application is open.
    pub(crate) async fn test_root(&self) -> Result<Option<Scope>, DatabaseError> {
        if self.test.refused {
            return Err(testing::refused(&self.name));
        }

        #[cfg(feature = "testing")]
        if self.test.root {
            return testing::root(self).await.map(Some);
        }

        Ok(None)
    }

    /// Whether the statements of the task go to the pool, each one on any connection: no
    /// transaction of the task, nor the one of a test. Two of them may run at the same time.
    pub(crate) fn on_pool(&self) -> bool {
        transaction::current(&self.name).is_none() && !self.test.root && !self.test.refused
    }

    /// Whether a replica answers the statement: a read, outside a transaction, and not
    /// after a write of the same request when the reads are sticky.
    fn reads_from_replica(&self, statement: &Statement) -> bool {
        !self.config.read.is_empty()
            && !statement.is_on_primary()
            && crate::sql::is_read(statement.sql())
            && !(self.config.sticky != Some(false) && sticky::stuck(&self.name))
    }

    /// The request, or the command, wrote to the primary: its next reads stay there.
    fn wrote(&self) {
        if !self.config.read.is_empty() {
            sticky::wrote(&self.name);
        }
    }

    /// What the log of queries needs of a statement, before it runs.
    fn watch(&self, statement: &Statement) -> Watch {
        Watch {
            sql: listen::wants_sql(&self.config).then(|| statement.sql().to_string()),
            place: statement.place(),
            started: Instant::now(),
        }
    }

    /// Tell what a statement did: the count, the log of queries and the listeners.
    fn observed(&self, watch: Watch, failed: bool) {
        listen::executed(
            &self.config,
            watch.sql.map(|sql| QueryExecuted {
                sql,
                connection: self.name.to_string(),
                time: watch.started.elapsed(),
                place: watch.place,
                failed,
            }),
        );
    }

    /// Run a statement in the transaction of the task, the one of the test, or the pool.
    pub(crate) async fn fetch(&self, statement: Statement) -> Result<Vec<Record>, DatabaseError> {
        let watch = self.watch(&statement);
        let result = match transaction::current(&self.name) {
            Some(scope) => scope.fetch(statement).await,
            None => match self.test_root().await {
                Ok(Some(root)) => root.fetch(statement).await,
                Ok(None) if self.reads_from_replica(&statement) => {
                    self.driver.read(statement).await
                }
                Ok(None) => {
                    // A read on the primary, as `use_write_connection()`, changed nothing.
                    if !crate::sql::is_read(statement.sql()) {
                        self.wrote();
                    }

                    self.driver.fetch(statement).await
                }
                Err(error) => Err(error),
            },
        };

        self.observed(watch, result.is_err());
        result.map_err(|error| self.named(error))
    }

    /// Run a statement in the transaction of the task, the one of the test, or the pool,
    /// and return how many rows it changed.
    pub(crate) async fn execute(&self, statement: Statement) -> Result<u64, DatabaseError> {
        let watch = self.watch(&statement);
        let result = match transaction::current(&self.name) {
            Some(scope) => scope.execute(statement).await,
            None => match self.test_root().await {
                Ok(Some(root)) => root.execute(statement).await,
                Ok(None) => {
                    self.wrote();
                    self.driver.execute(statement).await
                }
                Err(error) => Err(error),
            },
        };

        self.observed(watch, result.is_err());
        result.map_err(|error| self.named(error))
    }

    /// Run a statement in a transaction of `start_transaction()`.
    pub(crate) async fn fetch_in(
        &self,
        scope: &Scope,
        statement: Statement,
    ) -> Result<Vec<Record>, DatabaseError> {
        let watch = self.watch(&statement);
        let result = scope.fetch(statement).await;

        self.observed(watch, result.is_err());
        result.map_err(|error| self.named(error))
    }

    /// Run a statement in a transaction of `start_transaction()`, and return how many rows
    /// it changed.
    pub(crate) async fn execute_in(
        &self,
        scope: &Scope,
        statement: Statement,
    ) -> Result<u64, DatabaseError> {
        let watch = self.watch(&statement);
        let result = scope.execute(statement).await;

        self.observed(watch, result.is_err());
        result.map_err(|error| self.named(error))
    }

    /// An error of the driver with the name of the driver where it has none.
    pub(crate) fn named(&self, error: DatabaseError) -> DatabaseError {
        match error {
            DatabaseError::NotSupported { driver, method } if driver.is_empty() => {
                DatabaseError::NotSupported {
                    driver: self.config.driver.clone(),
                    method,
                }
            }
            error => error,
        }
    }
}

/// The queries, the transactions and the connections of the configuration `database`.
///
/// Each function uses the default connection, `DB_CONNECTION`; `Database::connection()`
/// chooses another.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let total: i64 = Database::raw("SELECT count(*) FROM users").scalar().await?;
///
/// Database::transaction(async || {
///     Database::raw("UPDATE users SET active = false WHERE id = ?").bind(7).execute().await?;
///
///     Ok::<(), DatabaseError>(())
/// })
/// .await?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Database;

impl Database {
    /// The connection with the name, of `database.connections`.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::NotConfigured`] when it is not there, and
    /// [`DatabaseError::DriverNotFound`] when its driver does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Database;
    ///
    /// let postgres = Database::connection("postgres")?;
    ///
    /// assert!(Database::connection("missing").is_err());
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    pub fn connection(name: &str) -> Result<Connection, DatabaseError> {
        DriverFactory::fabricate(name)
    }

    /// The default connection.
    fn default_connection() -> Result<Connection, DatabaseError> {
        DriverFactory::fabricate("default")
    }

    /// A query of SQL. Each `?` takes the next value of `bind()`, and each `??` the next one
    /// as a name, in double quotes. A text with `$1`, `$2` keeps its numbers, which is how
    /// the operators `?`, `?|` and `?&` of `jsonb` are written.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let users = Database::raw("SELECT * FROM users WHERE email = ?")
    ///     .bind("ana@example.com")
    ///     .fetch_all()
    ///     .await?;
    ///
    /// let vips = Database::raw("SELECT * FROM users WHERE meta ? $1").bind("vip").fetch_all().await?;
    /// # Ok(())
    /// # }
    /// ```
    #[track_caller]
    pub fn raw(sql: impl Into<RawSql>) -> Raw {
        Raw::new(Target::Connection(Self::default_connection()), sql.into())
    }

    /// A query of a table of the default connection, built a method at a time. The name may
    /// have an alias, as `orders as o`. See [`QueryBuilder`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::prelude::*;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let users = Database::table("users")
    ///     .filter(col("active").eq(true))
    ///     .order_by("name")
    ///     .find_many()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    #[track_caller]
    pub fn table(table: impl Into<String>) -> QueryBuilder {
        QueryBuilder::new(
            Target::Connection(Self::default_connection()),
            table.into(),
            Location::caller(),
        )
    }

    /// Open the connections of the default connection now.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::NotConnected`] when the database does not answer.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::connect().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn connect() -> Result<(), DatabaseError> {
        Self::default_connection()?.connect().await
    }

    /// Whether the default connection is open.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Database;
    ///
    /// assert!(!Database::is_connected());
    /// ```
    pub fn is_connected() -> bool {
        Self::default_connection().is_ok_and(|connection| connection.is_connected())
    }

    /// Close the default connection.
    ///
    /// # Errors
    ///
    /// The error of the driver.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::close().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn close() -> Result<(), DatabaseError> {
        Self::default_connection()?.close().await
    }

    /// Call the function after each query of every connection, with its SQL, its time and
    /// the place in the code that wrote it. The values never reach it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::{Database, QueryExecuted};
    ///
    /// Database::listen(|query: &QueryExecuted| {
    ///     if query.time.as_millis() > 100 {
    ///         println!("slow: {} at {:?}", query.sql, query.place);
    ///     }
    /// });
    /// ```
    pub fn listen(listener: impl Fn(&QueryExecuted) + Send + Sync + 'static) {
        listen::listen(listener);
    }

    /// Check how many queries ran since the start of the test, or since the last call, so
    /// a test catches a query in a loop. It counts the queries of the application, never
    /// the savepoints of Athenna.
    ///
    /// # Panics
    ///
    /// When another number of queries ran: it is an assert of a test.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::raw("SELECT 1").execute().await?;
    ///
    /// Database::assert_query_count(1);
    /// # Ok(())
    /// # }
    /// ```
    #[cfg(feature = "testing")]
    #[track_caller]
    pub fn assert_query_count(count: u64) {
        let ran = listen::take_count();

        assert_eq!(
            ran, count,
            "{ran} queries ran since the last check, and the test expected {count}"
        );
    }

    /// Close every connection opened, as the provider does when the application stops.
    ///
    /// # Errors
    ///
    /// The first error of a driver; the others still close.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::close_all().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn close_all() -> Result<(), DatabaseError> {
        let mut first = None;

        // The pools wait for the connections that the transactions of a test hold.
        #[cfg(feature = "testing")]
        crate::testing::forget(None);

        for driver in DriverFactory::built() {
            if let Err(error) = driver.close().await {
                first.get_or_insert(error);
            }
        }

        first.map_or(Ok(()), Err)
    }

    /// Run the function in a transaction of the default connection: every query inside
    /// it, models included, joins it. `Ok` commits, `Err` rolls back, and a nested call is
    /// a savepoint. A task of `tokio::spawn` inside it runs outside the transaction.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::{Database, DatabaseError};
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let id: i64 = Database::transaction(async || {
    ///     let id = Database::raw("INSERT INTO orders (total) VALUES (?) RETURNING id")
    ///         .bind(42)
    ///         .scalar()
    ///         .await?;
    ///
    ///     Database::raw("UPDATE users SET orders = orders + 1 WHERE id = ?").bind(7).execute().await?;
    ///
    ///     Ok::<i64, DatabaseError>(id)
    /// })
    /// .attempts(3)
    /// .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn transaction<'a, T, E, F, Fut>(function: F) -> InTransaction<'a, F>
    where
        F: FnMut() -> Fut + Send + 'a,
        Fut: Future<Output = Result<T, E>> + Send + 'a,
        E: From<DatabaseError>,
    {
        InTransaction::new(Self::default_connection(), function)
    }

    /// Open a transaction of the default connection: its queries go through
    /// it until `commit()` or `rollback()`, and it rolls back when dropped without either.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let trx = Database::start_transaction().await?;
    ///
    /// trx.raw("DELETE FROM sessions WHERE user_id = ?").bind(7).execute().await?;
    /// trx.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn start_transaction() -> Result<Transaction, DatabaseError> {
        Self::default_connection()?.start_transaction().await
    }

    /// Run the function while holding the lock of this name: one holder at a time, among
    /// every process and server of the database, so two requests that check and then
    /// create, as two bookings of the same time, run one after the other. The lock ends
    /// when the function ends, with an `Err` too, and when its connection closes.
    ///
    /// The function runs outside the transaction of the lock: its queries go as anywhere
    /// else, and its writes stay when it fails after them. For all or nothing, open the
    /// transaction inside the lock: a lock inside a transaction ends before the commit, so
    /// the next holder would not see the writes. With replicas, the function reads with
    /// `use_write_connection()`: a replica may not have the writes of the holder before yet.
    ///
    /// Each lock held takes a connection of the pool of its own, for its transaction: the
    /// pool needs more connections than the names held at the same time, for the queries
    /// of their functions. The tasks of a process that want the same name wait in a queue in
    /// memory, in the order they came, without a connection. The one that waits in the
    /// database waits a second at a time, so a task that stops waiting, as a request whose
    /// client left, gives its connection back within a second. The processes take the lock
    /// in no promised order, and each second of a wait writes an error of lock timeout in the
    /// log of the server.
    ///
    /// The lock turns off the `statement_timeout`, the `idle_in_transaction_session_timeout`
    /// and the `transaction_timeout` of its transaction, which would end it while the
    /// function runs. The `idle_transaction_timeout` of PgBouncer still ends it, and so does
    /// a connection that is lost: the function goes on, without the lock, and a warning in
    /// the log says so when it ends.
    ///
    /// A lock of the same name inside the function waits for itself, and two functions that
    /// take two names in opposite orders wait for each other: `.timeout()` ends the wait.
    /// The name is in the error of the timeout, so never build it from a secret. In a test,
    /// the name is of the test's process, as the rows of its transaction.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::LockTimeout`] when `.timeout()` ends first, the error of the
    /// function, or the error of the database, as the pool that has no connection free
    /// within its `acquire_timeout`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use std::time::Duration;
    ///
    /// use athenna_database::prelude::*;
    /// use serde_json::json;
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// let booking = Database::lock("bookings:7", async || {
    ///     let taken = Database::table("bookings")
    ///         .filter(col("professional_id").eq(7) & col("starts_at").eq("2027-01-04T10:00:00Z"))
    ///         .use_write_connection()
    ///         .exists()
    ///         .await?;
    ///
    ///     if taken {
    ///         return Ok(None);
    ///     }
    ///
    ///     Database::table("bookings")
    ///         .create(json!({ "professional_id": 7, "starts_at": "2027-01-04T10:00:00Z" }))
    ///         .await
    ///         .map(Some)
    /// })
    /// .timeout(Duration::from_secs(5))
    /// .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn lock<'a, T, E, F, Fut>(key: impl Into<String>, function: F) -> InLock<'a, F>
    where
        F: FnOnce() -> Fut + Send + 'a,
        Fut: Future<Output = Result<T, E>> + Send + 'a,
        E: From<DatabaseError>,
    {
        InLock::new(Self::default_connection(), key.into(), function)
    }

    /// Run the function after the commit of the transaction around this task, as sending
    /// the mail of an order only when the order was kept. Without a transaction, it runs
    /// now; after a rollback, never.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::{Database, DatabaseError};
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// Database::transaction(async || {
    ///     Database::raw("INSERT INTO orders (total) VALUES (?)").bind(42).execute().await?;
    ///     Database::after_commit(|| async { println!("Order saved") }).await;
    ///
    ///     Ok::<(), DatabaseError>(())
    /// })
    /// .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn after_commit<F, Fut>(function: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        match Self::default_connection() {
            Ok(connection) => connection.after_commit(function).await,
            Err(_) => function().await,
        }
    }

    /// Run the function outside the transactions of this task, as an audit log that must
    /// be kept even when the transaction rolls back.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::{Database, DatabaseError};
    ///
    /// # async fn example() -> Result<(), DatabaseError> {
    /// Database::transaction(async || {
    ///     Database::outside_transaction(async || {
    ///         Database::raw("INSERT INTO audits (action) VALUES (?)").bind("refund").execute().await
    ///     })
    ///     .await?;
    ///
    ///     Ok::<(), DatabaseError>(())
    /// })
    /// .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn outside_transaction<T, F, Fut>(function: F) -> T
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = T>,
    {
        transaction::outside(function()).await
    }

    /// The names of the databases of the server of the default connection.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let databases = Database::get_databases().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_databases() -> Result<Vec<String>, DatabaseError> {
        Self::default_connection()?.get_databases().await
    }

    /// The name of the database of the default connection.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let database = Database::get_current_database().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_current_database() -> Result<String, DatabaseError> {
        Self::default_connection()?.get_current_database().await
    }

    /// Whether the database exists in the server of the default connection.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let exists = Database::has_database("reports").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn has_database(database: &str) -> Result<bool, DatabaseError> {
        Self::default_connection()?.has_database(database).await
    }

    /// Create the database when it does not exist.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::create_database("reports").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn create_database(database: &str) -> Result<(), DatabaseError> {
        Self::default_connection()?.create_database(database).await
    }

    /// Drop the database when it exists.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::drop_database("reports").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn drop_database(database: &str) -> Result<(), DatabaseError> {
        Self::default_connection()?.drop_database(database).await
    }

    /// The names of the tables of the database of the default connection.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// let tables = Database::get_tables().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_tables() -> Result<Vec<String>, DatabaseError> {
        Self::default_connection()?.get_tables().await
    }

    /// Whether the table exists.
    ///
    /// # Errors
    ///
    /// The error of the database.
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
    pub async fn has_table(table: &str) -> Result<bool, DatabaseError> {
        Self::default_connection()?.has_table(table).await
    }

    /// Drop the table when it exists.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::drop_table("drafts").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn drop_table(table: &str) -> Result<(), DatabaseError> {
        Self::default_connection()?.drop_table(table).await
    }

    /// Delete every row of the table, and of the tables that point to it.
    ///
    /// # Errors
    ///
    /// The error of the database.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_database::Database;
    ///
    /// # async fn example() -> Result<(), athenna_database::DatabaseError> {
    /// Database::truncate("sessions").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn truncate(table: &str) -> Result<(), DatabaseError> {
        Self::default_connection()?.truncate(table).await
    }
}
