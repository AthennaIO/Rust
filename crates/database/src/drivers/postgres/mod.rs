#[cfg(feature = "testing")]
mod testing;
mod types;

use std::fmt;
use std::str::FromStr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use sqlx::encode::IsNull;
use sqlx::error::BoxDynError;
use sqlx::postgres::{
    PgArgumentBuffer, PgConnectOptions, PgConnection, PgDatabaseError, PgPool, PgPoolOptions,
    PgRow, PgSslMode, PgTypeInfo, PgValueFormat,
};
use sqlx::{
    AssertSqlSafe, Column as _, ConnectOptions as _, Connection as _, Encode, Executor as _,
    Postgres, Row as _, SqlSafeStr as _, Statement as _, Type, ValueRef as _,
};
use tokio::runtime::{Handle, Id};

use crate::transaction::TransactionOptions;
use crate::{
    Capabilities, ConnectionConfig, DatabaseError, Driver, Helper, Record, Session, SslMode,
    Statement, Value,
};
use uuid::Uuid;

/// The most pools of one connection, one for each runtime of Tokio that used it.
const RUNTIMES: usize = 4;

/// How long the reads skip a replica that did not connect.
const DOWN: Duration = Duration::from_secs(30);

/// Runs the queries of a connection `postgres` in PostgreSQL. It needs the feature
/// `postgres`.
///
/// Each value takes the type that PostgreSQL infers for its placeholder, so a text works
/// for a `uuid`, a date or an enum. The pool opens its connections on the
/// first query. Behind a pooler in transaction mode, as PgBouncer, turn `pooler` on: each
/// statement then runs in a transaction of its own, so it never changes of connection
/// halfway.
///
/// # Examples
///
/// ```
/// use athenna_database::{ConnectionConfig, PostgresDriver};
///
/// let driver = PostgresDriver::new("postgres", &ConnectionConfig::postgres())?;
///
/// assert!(format!("{driver:?}").contains("postgres"));
/// # Ok::<(), athenna_database::DatabaseError>(())
/// ```
pub struct PostgresDriver {
    connection: String,
    options: PgConnectOptions,
    min_connections: u32,
    max_connections: u32,
    acquire_timeout: Duration,
    statement_timeout: Option<Duration>,
    pooler: bool,
    /// The options of each replica of `.read([..])`.
    replicas: Vec<PgConnectOptions>,
    /// When each replica failed to connect: the reads skip it for a while.
    down: Mutex<Vec<Option<Instant>>>,
    /// The pools of each runtime: the primary is 0, and the replicas come after it.
    pools: Mutex<Vec<(Id, usize, PgPool)>>,
}

impl fmt::Debug for PostgresDriver {
    /// The name of the connection, never its options: they have the password.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PostgresDriver")
            .field("connection", &self.connection)
            .finish_non_exhaustive()
    }
}

impl PostgresDriver {
    /// The driver of a connection, without connecting.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::InvalidOption`] when the URL is not one of PostgreSQL.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::{ConnectionConfig, PostgresDriver};
    ///
    /// let config = ConnectionConfig::postgres().url("mysql://localhost".into());
    ///
    /// assert!(PostgresDriver::new("postgres", &config).is_err());
    /// ```
    pub fn new(connection: &str, config: &ConnectionConfig) -> Result<Self, DatabaseError> {
        let invalid = |option: &'static str, reason: &str| DatabaseError::InvalidOption {
            connection: connection.into(),
            option,
            reason: reason.into(),
        };
        let mut options = match &config.url {
            // The error of sqlx may have the URL, and the URL the password.
            Some(url) => {
                let url = url.expose();

                if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
                    return Err(invalid("url", "it is not a URL of PostgreSQL"));
                }

                PgConnectOptions::from_str(url)
                    .map_err(|_| invalid("url", "it is not a URL of PostgreSQL"))?
            }
            None => {
                let mut options = PgConnectOptions::new_without_pgpass();

                if let Some(host) = &config.host {
                    options = options.host(host);
                }

                if let Some(port) = config.port {
                    options = options.port(port);
                }

                if let Some(username) = &config.username {
                    options = options.username(username);
                }

                if let Some(password) = &config.password {
                    options = options.password(password.expose());
                }

                if let Some(database) = &config.database {
                    options = options.database(database);
                }

                options
            }
        };

        // The copy of the database for a test of `database = copy`.
        if let Some(copy) = &config.test_database {
            options = options.database(copy);
        }

        if let Some(mode) = config.ssl_mode {
            options = options.ssl_mode(match mode {
                SslMode::Disable => PgSslMode::Disable,
                SslMode::Prefer => PgSslMode::Prefer,
                SslMode::Require => PgSslMode::Require,
                SslMode::VerifyCa => PgSslMode::VerifyCa,
                SslMode::VerifyFull => PgSslMode::VerifyFull,
            });
        }

        let pooler = config.pooler.unwrap_or(false);

        // Athenna logs the queries itself, without their values.
        options = options
            .application_name("athenna")
            .disable_statement_logging();

        if pooler {
            // A pooler sends each transaction to any connection, where a named statement
            // does not exist, and refuses options at the start of a connection.
            options = options.statement_cache_capacity(0);
        } else if let Some(timeout) = config.statement_timeout {
            options = options.options([("statement_timeout", milliseconds(timeout))]);
        }

        // An address of the primary that a host does not replace.
        let pinned = std::env::var_os("PGHOSTADDR").is_some()
            || config
                .url
                .as_ref()
                .is_some_and(|url| url.expose().contains("hostaddr="));
        // The copy of a test is on the primary alone: its replicas would read it late.
        let hosts = match config.test_database {
            Some(_) => &[][..],
            None => &config.read[..],
        };
        let replicas = hosts
            .iter()
            .map(|host| replica(&options, pinned, host))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|reason| invalid("read", reason))?;

        for options in std::iter::once(&options).chain(&replicas) {
            warn_without_tls(connection, options);
        }

        let max_connections = config.max_connections.unwrap_or(10);

        if max_connections == 0 {
            return Err(invalid(
                "max_connections",
                "a pool needs one connection at least",
            ));
        }

        Ok(Self {
            connection: connection.into(),
            options,
            min_connections: config.min_connections.unwrap_or(0).min(max_connections),
            max_connections,
            acquire_timeout: config.acquire_timeout.unwrap_or(Duration::from_secs(30)),
            statement_timeout: config.statement_timeout,
            pooler,
            down: Mutex::new(vec![None; replicas.len()]),
            replicas,
            pools: Mutex::new(Vec::new()),
        })
    }

    /// The pool of sqlx of the runtime of Tokio that runs now, for the packages of Athenna.
    /// A project uses `Database` and the models instead.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::NotConnected`] outside a runtime of Tokio.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::{ConnectionConfig, PostgresDriver};
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let driver = PostgresDriver::new("postgres", &ConnectionConfig::postgres())?;
    /// let pool = driver.client()?;
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[doc(hidden)]
    pub fn client(&self) -> Result<PgPool, DatabaseError> {
        self.pool(0)
    }

    /// The pool of the primary, 0, or of a replica, in the runtime of Tokio that runs now.
    fn pool(&self, index: usize) -> Result<PgPool, DatabaseError> {
        // The connections of a pool belong to the runtime that opened them, so each runtime,
        // as each test, has its own pool.
        let runtime = Handle::try_current()
            .map_err(|_| DatabaseError::NotConnected {
                connection: self.connection.clone(),
                reason: "a query runs inside a runtime of Tokio".into(),
            })?
            .id();
        let mut pools = self.pools.lock().unwrap_or_else(PoisonError::into_inner);

        if let Some((_, _, pool)) = pools
            .iter()
            .find(|(id, each, _)| *id == runtime && *each == index)
        {
            return Ok(pool.clone());
        }

        let options = match index {
            0 => &self.options,
            index => self.replicas.get(index - 1).unwrap_or(&self.options),
        };
        let pool = PgPoolOptions::new()
            .min_connections(self.min_connections)
            .max_connections(self.max_connections)
            .acquire_timeout(self.acquire_timeout)
            .connect_lazy_with(options.clone());

        if pools.len() >= RUNTIMES * (1 + self.replicas.len()) {
            pools.remove(0);
        }

        pools.push((runtime, index, pool.clone()));
        Ok(pool)
    }

    /// The pool of the primary in this runtime, when it exists.
    fn existing(&self) -> Option<PgPool> {
        let runtime = Handle::try_current().ok()?.id();

        self.pools
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(id, index, _)| *id == runtime && *index == 0)
            .map(|(_, _, pool)| pool.clone())
    }

    /// A transaction with the options, and the `statement_timeout` behind a pooler.
    async fn start(
        &self,
        options: &TransactionOptions,
    ) -> Result<sqlx::Transaction<'static, Postgres>, DatabaseError> {
        self.start_on(&self.client()?, options, None).await
    }

    /// A transaction on a pool, with the `timeout` of a query over the one of the connection.
    async fn start_on(
        &self,
        pool: &PgPool,
        options: &TransactionOptions,
        timeout: Option<Duration>,
    ) -> Result<sqlx::Transaction<'static, Postgres>, DatabaseError> {
        let mut transaction = pool
            .begin_with(AssertSqlSafe(options.begin_sql()))
            .await
            .map_err(|error| query_error(&self.connection, error))?;

        self.give_timeout(&mut transaction, timeout).await?;
        Ok(transaction)
    }

    /// Give a transaction that starts the `timeout` of a query, or the one of the connection
    /// behind a pooler, which refuses it at the start of a connection.
    async fn give_timeout(
        &self,
        transaction: &mut PgConnection,
        timeout: Option<Duration>,
    ) -> Result<(), DatabaseError> {
        match timeout.or(self.statement_timeout.filter(|_| self.pooler)) {
            Some(timeout) => set_local(&self.connection, transaction, &milliseconds(timeout)).await,
            None => Ok(()),
        }
    }
}

/// What a statement of `PostgresDriver::limited()` did.
enum Ran {
    Rows(Vec<Record>),
    Changed(u64),
}

impl PostgresDriver {
    /// Run a statement of `.timeout()` in a transaction of its own, whose `SET LOCAL` ends
    /// with it, even when the future is dropped. A plan that a change of a column made stale
    /// fails its transaction: as outside one, the statement runs once more, in a new one on
    /// the same connection, whose plans are gone.
    async fn limited(
        &self,
        pool: &PgPool,
        sql: &str,
        values: &[Value],
        timeout: Duration,
        rows: bool,
    ) -> Result<Ran, DatabaseError> {
        limitable(&self.connection, sql)?;

        let mut connection = pool
            .acquire()
            .await
            .map_err(|error| query_error(&self.connection, error))?;
        let mut retried = false;

        loop {
            let begin = TransactionOptions::default().begin_sql();
            let mut transaction = connection
                .begin_with(AssertSqlSafe(begin))
                .await
                .map_err(|error| query_error(&self.connection, error))?;

            self.give_timeout(&mut transaction, Some(timeout)).await?;

            let ran = match rows {
                true => fetch(&self.connection, &mut transaction, sql, values, false)
                    .await
                    .map(Ran::Rows),
                false => execute(&self.connection, &mut transaction, sql, values, false)
                    .await
                    .map(Ran::Changed),
            };

            match ran {
                Ok(ran) => {
                    transaction
                        .commit()
                        .await
                        .map_err(|error| query_error(&self.connection, error))?;
                    return Ok(ran);
                }
                Err(error) if !retried && replanned(&error) => retried = true,
                Err(error) => return Err(error),
            }
        }
    }

    /// Run a statement that returns rows on the primary, 0, or on a replica.
    async fn fetch_on(
        &self,
        index: usize,
        sql: &str,
        values: &[Value],
        timeout: Option<Duration>,
    ) -> Result<Vec<Record>, DatabaseError> {
        let pool = self.pool(index)?;

        if let Some(timeout) = timeout {
            return match self.limited(&pool, sql, values, timeout, true).await? {
                Ran::Rows(rows) => Ok(rows),
                Ran::Changed(_) => Ok(Vec::new()),
            };
        }

        if self.pooler && crate::sql::outside_transaction(sql) {
            return alone(&self.connection, sql, values)?
                .fetch_all(&pool)
                .await
                .map_err(|error| query_error(&self.connection, error))
                .and_then(|rows| rows.iter().map(record).collect());
        }

        if self.pooler {
            let options = TransactionOptions::default();
            let mut transaction = self.start_on(&pool, &options, None).await?;
            let rows = fetch(&self.connection, &mut transaction, sql, values, false).await?;

            commit(&self.connection, transaction).await?;
            return Ok(rows);
        }

        let mut connection = pool
            .acquire()
            .await
            .map_err(|error| query_error(&self.connection, error))?;

        fetch(&self.connection, &mut connection, sql, values, true).await
    }

    /// Whether the replica failed to connect a moment ago.
    fn is_down(&self, replica: usize) -> bool {
        self.down
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(replica)
            .copied()
            .flatten()
            .is_some_and(|since| since.elapsed() < DOWN)
    }

    /// Leave the replica out of the reads for a while.
    fn mark_down(&self, replica: usize) {
        if let Some(since) = self
            .down
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(replica)
        {
            *since = Some(Instant::now());
        }
    }
}

impl Driver for PostgresDriver {
    type Session = PostgresSession;

    fn capabilities(&self) -> Capabilities {
        Capabilities::all()
    }

    async fn connect(&self) -> Result<(), DatabaseError> {
        let pool = self.client()?;

        pool.acquire()
            .await
            .map(drop)
            .map_err(|error| query_error(&self.connection, error))
    }

    fn is_connected(&self) -> bool {
        self.existing()
            .is_some_and(|pool| !pool.is_closed() && pool.size() > 0)
    }

    async fn close(&self) -> Result<(), DatabaseError> {
        let runtime = Handle::try_current().ok().map(|handle| handle.id());
        let pools: Vec<PgPool> =
            std::mem::take(&mut *self.pools.lock().unwrap_or_else(PoisonError::into_inner))
                .into_iter()
                .filter(|(id, _, _)| Some(*id) == runtime)
                .map(|(_, _, pool)| pool)
                .collect();

        for pool in pools {
            pool.close().await;
        }

        Ok(())
    }

    async fn fetch(&self, statement: Statement) -> Result<Vec<Record>, DatabaseError> {
        let timeout = statement.timeout();
        let (sql, values) = statement.into_parts();
        let (sql, values) = crate::sql::postgres(&sql, values)?;

        self.fetch_on(0, &sql, &values, timeout).await
    }

    async fn read(&self, statement: Statement) -> Result<Vec<Record>, DatabaseError> {
        let timeout = statement.timeout();
        let (sql, values) = statement.into_parts();
        let (sql, values) = crate::sql::postgres(&sql, values)?;
        let count = self.replicas.len();
        // A replica at random, then the others when it does not connect, then the primary.
        let first = usize::try_from(Uuid::new_v4().as_u128() % count.max(1) as u128).unwrap_or(0);

        for step in 0..count {
            let replica = (first + step) % count;

            if self.is_down(replica) {
                continue;
            }

            match self.fetch_on(replica + 1, &sql, &values, timeout).await {
                // A replica with connections open is busy, not down.
                Err(DatabaseError::NotConnected { reason, .. })
                    if self.pool(replica + 1).is_ok_and(|pool| pool.size() == 0) =>
                {
                    self.mark_down(replica);
                    tracing::warn!(
                        target: "athenna_database",
                        connection = %self.connection,
                        replica = self.replicas[replica].get_host(),
                        reason = %reason,
                        "A replica did not connect, so the reads skip it for 30 seconds"
                    );
                }
                result => return result,
            }
        }

        self.fetch_on(0, &sql, &values, timeout).await
    }

    async fn execute(&self, statement: Statement) -> Result<u64, DatabaseError> {
        let timeout = statement.timeout();
        let (sql, values) = statement.into_parts();
        let (sql, values) = crate::sql::postgres(&sql, values)?;

        if let Some(timeout) = timeout {
            return match self
                .limited(&self.client()?, &sql, &values, timeout, false)
                .await?
            {
                Ran::Changed(changed) => Ok(changed),
                Ran::Rows(rows) => Ok(rows.len() as u64),
            };
        }

        if self.pooler && crate::sql::outside_transaction(&sql) {
            let pool = self.client()?;

            return alone(&self.connection, &sql, &values)?
                .execute(&pool)
                .await
                .map_err(|error| query_error(&self.connection, error))
                .map(|done| done.rows_affected());
        }

        if self.pooler {
            let mut transaction = self.start(&TransactionOptions::default()).await?;
            let changed = execute(&self.connection, &mut transaction, &sql, &values, false).await?;

            commit(&self.connection, transaction).await?;
            return Ok(changed);
        }

        let mut connection = self
            .client()?
            .acquire()
            .await
            .map_err(|error| query_error(&self.connection, error))?;

        execute(&self.connection, &mut connection, &sql, &values, true).await
    }

    async fn begin(&self, options: TransactionOptions) -> Result<PostgresSession, DatabaseError> {
        Ok(PostgresSession {
            connection: self.connection.clone(),
            transaction: self.start(&options).await?,
            restore: None,
        })
    }

    fn helper(&self, helper: Helper) -> Result<Statement, DatabaseError> {
        let name = |name: &str| crate::sql::quote_name(name);
        let statement = match helper {
            Helper::GetDatabases => Statement::new(
                "SELECT datname FROM pg_database WHERE NOT datistemplate ORDER BY datname",
                Vec::new(),
            ),
            Helper::GetCurrentDatabase => Statement::new("SELECT current_database()", Vec::new()),
            Helper::HasDatabase(database) => Statement::new(
                "SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = ?)",
                vec![Value::Text(database)],
            ),
            Helper::CreateDatabase(database) => {
                Statement::new(format!("CREATE DATABASE {}", name(&database)?), Vec::new())
            }
            Helper::DropDatabase(database) => Statement::new(
                format!("DROP DATABASE IF EXISTS {}", name(&database)?),
                Vec::new(),
            ),
            Helper::GetTables => Statement::new(
                "SELECT table_name::text FROM information_schema.tables \
                 WHERE table_schema = current_schema() AND table_type = 'BASE TABLE' \
                 ORDER BY table_name",
                Vec::new(),
            ),
            Helper::HasTable(table) => Statement::new(
                "SELECT to_regclass(?) IS NOT NULL",
                vec![Value::Text(name(&table)?)],
            ),
            Helper::DropTable(table) => Statement::new(
                format!("DROP TABLE IF EXISTS {}", name(&table)?),
                Vec::new(),
            ),
            Helper::Truncate(table) => Statement::new(
                format!("TRUNCATE TABLE {} CASCADE", name(&table)?),
                Vec::new(),
            ),
        };

        Ok(statement)
    }
}

/// A transaction of PostgreSQL: one connection of the pool until the commit or the
/// rollback. Dropped without either, it rolls back. It needs the feature `postgres`.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::Database;
///
/// # async fn example() -> Result<(), athenna_database::DatabaseError> {
/// let trx = Database::start_transaction().await?;
///
/// trx.raw("DELETE FROM sessions").execute().await?;
/// trx.commit().await?;
/// # Ok(())
/// # }
/// ```
pub struct PostgresSession {
    connection: String,
    transaction: sqlx::Transaction<'static, Postgres>,
    /// The `statement_timeout` of the transaction, changed by a statement of `.timeout()`: it
    /// goes back before the next statement without one, or the next savepoint. So a commit
    /// right after costs nothing, and a failure, or a future dropped halfway, leaves nothing
    /// behind.
    restore: Option<String>,
}

impl PostgresSession {
    /// Give the transaction the `timeout` of the next statement, or its own one back. A
    /// transaction that a statement ended runs nothing but its end, or a `ROLLBACK TO` of the
    /// application, which needs no timeout: the old value waits for the next statement.
    async fn limit(&mut self, timeout: Option<Duration>) -> Result<(), DatabaseError> {
        let limited = match timeout {
            Some(timeout) => self.set(timeout).await,
            None => self.restore().await,
        };

        match limited {
            Err(error) if aborted(&error) => Ok(()),
            limited => limited,
        }
    }

    /// Give the transaction a `statement_timeout`, keeping its own one first: a future
    /// dropped halfway leaves it to put back. `SHOW` and `SET LOCAL` take no snapshot, so a
    /// `SET TRANSACTION` may still come after them.
    async fn set(&mut self, timeout: Duration) -> Result<(), DatabaseError> {
        if self.restore.is_none() {
            let own = sqlx::raw_sql("SHOW statement_timeout")
                .fetch_one(&mut *self.transaction)
                .await
                .and_then(|row| row.try_get::<String, _>(0))
                .map_err(|error| query_error(&self.connection, error))?;

            self.restore = Some(own);
        }

        set_local(
            &self.connection,
            &mut self.transaction,
            &milliseconds(timeout),
        )
        .await
    }

    /// Put back the `statement_timeout` that a statement of `.timeout()` changed.
    async fn restore(&mut self) -> Result<(), DatabaseError> {
        if let Some(own) = self.restore.clone() {
            set_local(&self.connection, &mut self.transaction, &own).await?;
            self.restore = None;
        }

        Ok(())
    }
}

impl fmt::Debug for PostgresSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PostgresSession")
            .field("connection", &self.connection)
            .finish_non_exhaustive()
    }
}

impl Session for PostgresSession {
    async fn fetch(&mut self, statement: Statement) -> Result<Vec<Record>, DatabaseError> {
        let timeout = statement.timeout();
        let (sql, values) = statement.into_parts();
        let (sql, values) = crate::sql::postgres(&sql, values)?;

        self.limit(timeout).await?;

        fetch(
            &self.connection,
            &mut self.transaction,
            &sql,
            &values,
            false,
        )
        .await
    }

    async fn execute(&mut self, statement: Statement) -> Result<u64, DatabaseError> {
        let timeout = statement.timeout();
        let (sql, values) = statement.into_parts();
        let (sql, values) = crate::sql::postgres(&sql, values)?;

        self.limit(timeout).await?;

        execute(
            &self.connection,
            &mut self.transaction,
            &sql,
            &values,
            false,
        )
        .await
    }

    async fn savepoint(&mut self, name: &str) -> Result<(), DatabaseError> {
        // Before the savepoint, where its `ROLLBACK TO` can't undo it.
        self.restore().await?;

        simple(
            &self.connection,
            &mut self.transaction,
            format!("SAVEPOINT {name}"),
        )
        .await
    }

    async fn release(&mut self, name: &str) -> Result<(), DatabaseError> {
        simple(
            &self.connection,
            &mut self.transaction,
            format!("RELEASE SAVEPOINT {name}"),
        )
        .await
    }

    async fn rollback_to(&mut self, name: &str) -> Result<(), DatabaseError> {
        let sql = format!("ROLLBACK TO SAVEPOINT {name}");

        simple(&self.connection, &mut self.transaction, sql).await
    }

    async fn commit(self) -> Result<(), DatabaseError> {
        commit(&self.connection, self.transaction).await
    }

    async fn rollback(self) -> Result<(), DatabaseError> {
        self.transaction
            .rollback()
            .await
            .map_err(|error| query_error(&self.connection, error))
    }
}

async fn commit(
    connection: &str,
    transaction: sqlx::Transaction<'static, Postgres>,
) -> Result<(), DatabaseError> {
    transaction
        .commit()
        .await
        .map_err(|error| query_error(connection, error))
}

/// The options of a replica: those of the primary, on another host, as `10.0.0.7:5433`.
fn replica(
    primary: &PgConnectOptions,
    pinned: bool,
    host: &str,
) -> Result<PgConnectOptions, &'static str> {
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') => (
            name,
            Some(
                port.parse::<u16>()
                    .map_err(|_| "the port of a replica is a number")?,
            ),
        ),
        _ => (host, None),
    };

    if name.is_empty() {
        return Err("a replica needs a host");
    }

    // sqlx keeps them over the host, so the replica would be the primary.
    if primary.get_socket().is_some() || pinned {
        return Err("the replicas need a primary on a host, without a socket nor `hostaddr`");
    }

    let mut options = primary.clone().host(name).application_name("athenna-read");

    if let Some(port) = port {
        options = options.port(port);
    }

    Ok(options)
}

/// Warn, in production, about a connection to another machine that may go without TLS,
/// where anyone on the way reads the queries and the password.
fn warn_without_tls(connection: &str, options: &PgConnectOptions) {
    let environment: String = athenna_config::env("APP_ENV", "production");
    let host = options.get_host();
    let local = options.get_socket().is_some()
        || host.starts_with('/')
        || matches!(host, "localhost" | "127.0.0.1" | "::1");
    let optional = matches!(
        options.get_ssl_mode(),
        PgSslMode::Disable | PgSslMode::Allow | PgSslMode::Prefer
    );

    if environment == "production" && !local && optional {
        tracing::warn!(
            target: "athenna_database",
            connection,
            "The connection may go without TLS: give it `.ssl_mode(SslMode::Require)`, or \
             `sslmode=require` in its URL"
        );
    }
}

/// A statement that PostgreSQL refuses inside a transaction, as `CREATE DATABASE`, behind a
/// pooler: one message, so the pooler cannot split it among its connections. It takes no
/// values, which would need a second message.
fn alone(connection: &str, sql: &str, values: &[Value]) -> Result<sqlx::RawSql, DatabaseError> {
    match values.is_empty() {
        true => Ok(sqlx::raw_sql(AssertSqlSafe(sql.to_string()))),
        false => Err(DatabaseError::InvalidSql {
            reason: format!(
                "the connection \"{connection}\" is behind a pooler, where a statement that \
                 runs outside a transaction, as `CREATE DATABASE`, takes no values"
            ),
        }),
    }
}

/// A statement of SQL without values, as `SAVEPOINT athenna_1`.
async fn simple(
    connection: &str,
    handle: &mut PgConnection,
    sql: String,
) -> Result<(), DatabaseError> {
    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(handle)
        .await
        .map(drop)
        .map_err(|error| query_error(connection, error))
}

/// A value with the type that PostgreSQL inferred for its placeholder, in its bytes.
struct Param {
    kind: PgTypeInfo,
    bytes: Option<Vec<u8>>,
}

impl Type<Postgres> for Param {
    fn type_info() -> PgTypeInfo {
        PgTypeInfo::with_name("TEXT")
    }

    fn compatible(_: &PgTypeInfo) -> bool {
        true
    }
}

impl Encode<'_, Postgres> for Param {
    fn encode_by_ref(&self, buffer: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        match &self.bytes {
            Some(bytes) => {
                buffer.extend_from_slice(bytes);
                Ok(IsNull::No)
            }
            None => Ok(IsNull::Yes),
        }
    }

    fn produces(&self) -> Option<PgTypeInfo> {
        Some(self.kind.clone())
    }
}

/// The values of a statement in the types that PostgreSQL asks: it says them once for each
/// text on each connection, and sqlx keeps the answer with the statement.
async fn params(
    connection: &str,
    handle: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<Vec<Param>, DatabaseError> {
    let statement = handle
        .prepare(AssertSqlSafe(sql.to_string()).into_sql_str())
        .await
        .map_err(|error| query_error(connection, error))?;
    let kinds: Vec<PgTypeInfo> = match statement.parameters() {
        Some(sqlx::Either::Left(kinds)) => kinds.to_vec(),
        _ => Vec::new(),
    };

    if kinds.len() != values.len() {
        return Err(DatabaseError::WrongBindings {
            placeholders: kinds.len(),
            values: values.len(),
        });
    }

    values
        .iter()
        .zip(kinds)
        .enumerate()
        .map(|(index, (value, kind))| {
            Ok(Param {
                bytes: types::encode(value, &kind, index + 1)?,
                kind,
            })
        })
        .collect()
}

/// Whether PostgreSQL refused a type that sqlx kept from before a migration: the types are
/// asked again, once. In a transaction the failure already aborted it, so the types are
/// only forgotten, and the error goes back.
fn stale(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.code())
        .is_some_and(|code| code == "42804" || code == "42883")
}

async fn fetch(
    connection: &str,
    handle: &mut PgConnection,
    sql: &str,
    values: &[Value],
    retry: bool,
) -> Result<Vec<Record>, DatabaseError> {
    let mut retried = false;

    loop {
        let mut query = sqlx::query(AssertSqlSafe(sql.to_string()));

        for param in params(connection, handle, sql, values).await? {
            query = query.bind(param);
        }

        match query.fetch_all(&mut *handle).await {
            Ok(rows) => return rows.iter().map(record).collect(),
            Err(error) if !retried && stale(&error) => {
                retried = true;

                let cleared = handle.clear_cached_statements().await;

                if !retry {
                    return Err(query_error(connection, error));
                }

                cleared.map_err(|error| query_error(connection, error))?;
            }
            Err(error) => return Err(query_error(connection, error)),
        }
    }
}

async fn execute(
    connection: &str,
    handle: &mut PgConnection,
    sql: &str,
    values: &[Value],
    retry: bool,
) -> Result<u64, DatabaseError> {
    let mut retried = false;

    loop {
        let mut query = sqlx::query(AssertSqlSafe(sql.to_string()));

        for param in params(connection, handle, sql, values).await? {
            query = query.bind(param);
        }

        match query.execute(&mut *handle).await {
            Ok(done) => return Ok(done.rows_affected()),
            Err(error) if !retried && stale(&error) => {
                retried = true;

                let cleared = handle.clear_cached_statements().await;

                if !retry {
                    return Err(query_error(connection, error));
                }

                cleared.map_err(|error| query_error(connection, error))?;
            }
            Err(error) => return Err(query_error(connection, error)),
        }
    }
}

/// A row as JSON, each column by its type.
fn record(row: &PgRow) -> Result<Record, DatabaseError> {
    let mut record = Record::new();

    for (index, column) in row.columns().iter().enumerate() {
        let raw = row
            .try_get_raw(index)
            .map_err(|error| DatabaseError::Decode {
                reason: error.to_string(),
            })?;
        let value = match raw.is_null() {
            true => serde_json::Value::Null,
            false => {
                let bytes = raw.as_bytes().map_err(|error| DatabaseError::Decode {
                    reason: error.to_string(),
                })?;

                match raw.format() {
                    PgValueFormat::Binary => {
                        types::decode(bytes, column.type_info(), column.name())?
                    }
                    PgValueFormat::Text => {
                        serde_json::Value::String(String::from_utf8_lossy(bytes).into())
                    }
                }
            }
        };

        record.insert(column.name(), value);
    }

    Ok(record)
}

/// An error of sqlx as one of Athenna. The message of PostgreSQL for a value that does not
/// fit its type has the value, so it is cut; the `DETAIL`, which has the values of a
/// repeated key, is never used.
fn query_error(connection: &str, error: sqlx::Error) -> DatabaseError {
    let not_connected = |reason: String| DatabaseError::NotConnected {
        connection: connection.into(),
        reason,
    };

    match error {
        sqlx::Error::Database(error) => {
            let Some(error) = error.try_downcast_ref::<PgDatabaseError>() else {
                return DatabaseError::Query {
                    code: error.code().map(Into::into),
                    message: error.message().into(),
                };
            };
            let table = error.table().map(String::from);
            let constraint = error.constraint().map(String::from);

            match error.code() {
                "23505" => DatabaseError::UniqueViolation {
                    table,
                    columns: key_columns(error.detail()),
                    constraint,
                },
                "23502" => DatabaseError::NotNullViolation {
                    table,
                    column: error.column().map(String::from),
                },
                "23503" => DatabaseError::ForeignKeyViolation {
                    table,
                    column: key_columns(error.detail()).into_iter().next(),
                    constraint,
                },
                "23514" => DatabaseError::CheckViolation { table, constraint },
                "57014" => DatabaseError::QueryTimeout {
                    connection: connection.into(),
                },
                // A wrong password, a database that does not exist, too many connections,
                // or a server that stops.
                code if code.starts_with("08")
                    || code.starts_with("28")
                    || matches!(code, "3D000" | "53300" | "57P01" | "57P02" | "57P03") =>
                {
                    not_connected(error.message().into())
                }
                code => DatabaseError::Query {
                    message: match code.starts_with("22") {
                        true => without_values(error.message()),
                        false => error.message().to_string(),
                    },
                    code: Some(code.to_string()),
                },
            }
        }
        sqlx::Error::PoolTimedOut => {
            not_connected("no connection of the pool was free in time".into())
        }
        sqlx::Error::PoolClosed => not_connected("the pool was closed".into()),
        sqlx::Error::RowNotFound => DatabaseError::NotFoundData {
            connection: connection.into(),
        },
        error @ (sqlx::Error::Io(_)
        | sqlx::Error::Tls(_)
        | sqlx::Error::Protocol(_)
        | sqlx::Error::Configuration(_)
        | sqlx::Error::WorkerCrashed) => not_connected(error.to_string()),
        error => DatabaseError::Query {
            code: None,
            message: error.to_string(),
        },
    }
}

/// A message of a value that does not fit, without the value: PostgreSQL quotes it, as in
/// `value "99999999999" is out of range for type integer`.
fn without_values(message: &str) -> String {
    let message = message.split(": \"").next().unwrap_or_default();
    let cut = match (message.find('"'), message.rfind('"')) {
        (Some(start), Some(end)) if start < end => {
            format!("{}{}", &message[..start], &message[end + 1..])
        }
        _ => message.to_string(),
    };

    cut.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The columns of `Key (company_id, email)=(..)` of a `DETAIL`, without the values.
fn key_columns(detail: Option<&str>) -> Vec<String> {
    detail
        .and_then(|detail| detail.strip_prefix("Key ("))
        .and_then(|rest| rest.split_once(")=("))
        .map(|(columns, _)| columns.split(", ").map(String::from).collect())
        .unwrap_or_default()
}

/// A duration as the milliseconds of an option of PostgreSQL, as `30000`: at least 1, since
/// 0 turns a timeout off, and at most an `i32`, the most that PostgreSQL takes.
fn milliseconds(duration: Duration) -> String {
    duration.as_millis().clamp(1, i32::MAX as u128).to_string()
}

/// Give the transaction a `statement_timeout`, in milliseconds or as `SHOW` wrote it, as
/// `30s`.
async fn set_local(
    connection: &str,
    handle: &mut PgConnection,
    value: &str,
) -> Result<(), DatabaseError> {
    let sql = format!(
        "SET LOCAL statement_timeout = '{}'",
        value.replace('\'', "''")
    );

    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(&mut *handle)
        .await
        .map(drop)
        .map_err(|error| query_error(connection, error))
}

/// Whether the error is of a transaction that a statement ended.
fn aborted(error: &DatabaseError) -> bool {
    matches!(error, DatabaseError::Query { code: Some(code), .. } if code == "25P02")
}

/// Whether PostgreSQL refused a plan that a change of a column made stale, as `stale()`.
fn replanned(error: &DatabaseError) -> bool {
    matches!(error, DatabaseError::Query { code: Some(code), .. } if code == "42804" || code == "42883")
}

/// Whether `.timeout()` can limit the statement: one that runs outside a transaction, as
/// `VACUUM`, can't have a `SET LOCAL`, and a `SET` would stay in the connection of the pool.
fn limitable(connection: &str, sql: &str) -> Result<(), DatabaseError> {
    match crate::sql::outside_transaction(sql) {
        true => Err(DatabaseError::InvalidSql {
            reason: format!(
                "`.timeout()` can't limit a statement that runs outside a transaction, as \
                 `VACUUM` or `CREATE INDEX CONCURRENTLY`: give the connection \"{connection}\" a \
                 `statement_timeout`"
            ),
        }),
        false => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timeout_of_postgresql_is_between_one_millisecond_and_an_i32() {
        assert_eq!(milliseconds(Duration::ZERO), "1");
        assert_eq!(milliseconds(Duration::from_secs(5)), "5000");
        assert_eq!(milliseconds(Duration::MAX), i32::MAX.to_string());
    }

    #[test]
    fn the_columns_of_a_key_leave_its_values_out() {
        assert_eq!(
            key_columns(Some(
                "Key (company_id, email)=(7, ana@example.com) already exists."
            )),
            ["company_id", "email"]
        );
        assert!(key_columns(None).is_empty());
    }
}
