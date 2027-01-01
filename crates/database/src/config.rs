use std::collections::BTreeMap;
use std::time::Duration;

use athenna_common::Secret;
use athenna_config::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The configuration of database, in the section `database`.
///
/// Return it from a `#[config]` function to create your own connections. `DB_CONNECTION`
/// chooses the default connection, `postgres` when it is not set.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_config::prelude::*;
/// use athenna_database::prelude::*;
/// use std::time::Duration;
///
/// #[config]
/// fn database() -> DatabaseConfig {
///     DatabaseConfig {
///         connections: DatabaseConfig::connections([
///             ("postgres", ConnectionConfig::postgres().pool(1, 10)),
///             ("reports", ConnectionConfig::postgres().statement_timeout(Duration::from_secs(60))),
///         ]),
///         ..DatabaseConfig::default()
///     }
/// }
///
/// let database = Config::get::<DatabaseConfig>();
///
/// assert_eq!(database.default, "postgres");
/// assert_eq!(database.connections["postgres"].max_connections, Some(10));
/// ```
#[section("database")]
#[derive(Debug, Clone)]
pub struct DatabaseConfig {
    /// The connection of `Database::raw()` and the other functions of `Database`, from
    /// `DB_CONNECTION`.
    #[env("DB_CONNECTION", default = "postgres")]
    pub default: String,

    /// The connections, by name.
    #[default(default_connections())]
    pub connections: BTreeMap<String, ConnectionConfig>,

    /// The most rows of a page of `paginate()` and `cursor_paginate()`, from `DB_MAX_LIMIT`:
    /// a larger limit, as one that a client sent, is this one. `.trusted()` lifts it for a
    /// limit that the code chose.
    #[env("DB_MAX_LIMIT", default = 10000)]
    pub max_limit: u64,
}

impl Default for DatabaseConfig {
    /// The configuration of the environment, as when there is no `#[config]` function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::DatabaseConfig;
    ///
    /// assert!(DatabaseConfig::default().connections.contains_key("postgres"));
    /// ```
    fn default() -> Self {
        Self::from_env()
    }
}

impl DatabaseConfig {
    /// The connections of a list of names and connections.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::{ConnectionConfig, DatabaseConfig};
    ///
    /// let connections = DatabaseConfig::connections([("postgres", ConnectionConfig::postgres())]);
    ///
    /// assert_eq!(connections["postgres"].driver, "postgres");
    /// ```
    pub fn connections<N: Into<String>>(
        connections: impl IntoIterator<Item = (N, ConnectionConfig)>,
    ) -> BTreeMap<String, ConnectionConfig> {
        connections
            .into_iter()
            .map(|(name, connection)| (name.into(), connection))
            .collect()
    }
}

/// The connections without a configuration: `postgres`, of the `DB_*` variables.
fn default_connections() -> BTreeMap<String, ConnectionConfig> {
    DatabaseConfig::connections([("postgres", ConnectionConfig::postgres())])
}

/// How a connection uses TLS, as `sslmode` of PostgreSQL.
///
/// # Examples
///
/// ```
/// use athenna_database::{ConnectionConfig, SslMode};
///
/// let connection = ConnectionConfig::postgres().ssl_mode(SslMode::VerifyFull);
///
/// assert_eq!(connection.ssl_mode, Some(SslMode::VerifyFull));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum SslMode {
    /// Never TLS.
    Disable,
    /// TLS when the server has it. The default of PostgreSQL.
    Prefer,
    /// Always TLS, without checking the certificate.
    Require,
    /// Always TLS, with a certificate signed by a known authority.
    VerifyCa,
    /// Always TLS, with a certificate of a known authority for this host.
    VerifyFull,
}

/// Where a database is and how to use it: the options of one connection of
/// `database.connections`.
///
/// Start it with its driver, as `ConnectionConfig::postgres()`, and add the options. A text
/// written in the code needs `.into()`; an empty text leaves the option out. Its `Debug`
/// never shows the URL or the password.
///
/// # Examples
///
/// ```
/// use athenna_database::ConnectionConfig;
/// use std::time::Duration;
///
/// let connection = ConnectionConfig::postgres()
///     .url("postgres://ana:secret@db.example.com:5432/orders".into())
///     .pool(2, 20)
///     .statement_timeout(Duration::from_secs(30));
///
/// assert_eq!(connection.min_connections, Some(2));
/// assert!(!format!("{connection:?}").contains("secret"));
/// ```
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectionConfig {
    /// The driver, as `postgres`.
    pub driver: String,
    /// The URL, as `postgres://user:password@host:5432/database?sslmode=require`, from
    /// `DB_URL`. Without it, the URL of `host`, `port` and the other options.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<Secret<String>>,
    /// The host, from `DB_HOST`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// The port, from `DB_PORT`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The user, from `DB_USERNAME`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// The password, from `DB_PASSWORD`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<Secret<String>>,
    /// The name of the database, from `DB_DATABASE`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// Log each query with its time, never its values, from `DB_DEBUG`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub debug: Option<bool>,
    /// The connections that the pool keeps open, 0 when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_connections: Option<u32>,
    /// The most connections of the pool, 10 when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_connections: Option<u32>,
    /// A query that runs longer fails with `E_QUERY_TIMEOUT`. Without it, a query has no
    /// limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statement_timeout: Option<Duration>,
    /// How long a query waits for a free connection of the pool, 30 seconds when it has
    /// none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acquire_timeout: Option<Duration>,
    /// How the connection uses TLS. Without it, the `sslmode` of the URL, or `prefer`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssl_mode: Option<SslMode>,
    /// The database is behind a pooler in transaction mode, as PgBouncer, from
    /// `DB_POOLER`: no named prepared statements and no options at the start of a
    /// connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pooler: Option<bool>,
    /// The hosts of the replicas that answer the reads, as `replica-1.example.com` or
    /// `10.0.0.7:5433`, with the user, the password and the database of the connection.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub read: Vec<String>,
    /// After a write, the reads of the same request, or command, stay on the primary, which
    /// already has it. `true` when it is missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sticky: Option<bool>,
    /// A query that takes longer is logged as a warning, with its place in the code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slow_query: Option<Duration>,
    /// The options of a driver of the project, by name.
    #[serde(flatten)]
    pub options: BTreeMap<String, Value>,
    /// The copy of the database that a test of `database = copy` uses in its place.
    #[serde(skip)]
    pub(crate) test_database: Option<String>,
}

impl ConnectionConfig {
    /// A connection of the driver, without options.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// let connection = ConnectionConfig::new("timescale").option("chunk", "7 days");
    ///
    /// assert_eq!(connection.driver, "timescale");
    /// ```
    pub fn new(driver: impl Into<String>) -> Self {
        Self {
            driver: driver.into(),
            ..Self::default()
        }
    }

    /// A connection of PostgreSQL, of the variables `DB_URL`, or `DB_HOST` (`localhost`),
    /// `DB_PORT` (5432), `DB_USERNAME` (`root`), `DB_PASSWORD` (`root`) and `DB_DATABASE`
    /// (`athenna`), with `DB_DEBUG` and `DB_POOLER`. It needs the feature `postgres` to
    /// run queries.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// let connection = ConnectionConfig::postgres();
    ///
    /// assert_eq!(connection.driver, "postgres");
    /// assert_eq!(connection.port, Some(5432));
    /// ```
    pub fn postgres() -> Self {
        Self {
            url: filled(env("DB_URL", "")).map(Secret::new),
            host: filled(env("DB_HOST", "localhost")),
            port: Some(env("DB_PORT", 5432)),
            username: filled(env("DB_USERNAME", "root")),
            password: filled(env("DB_PASSWORD", "root")).map(Secret::new),
            database: filled(env("DB_DATABASE", "athenna")),
            debug: Some(env("DB_DEBUG", false)),
            pooler: Some(env("DB_POOLER", false)),
            ..Self::new("postgres")
        }
    }

    /// Use the URL instead of `host`, `port` and the other options. An empty text leaves
    /// it out.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// let connection = ConnectionConfig::postgres().url("postgres://localhost/orders".into());
    ///
    /// assert!(connection.url.is_some());
    /// ```
    pub fn url(mut self, url: String) -> Self {
        self.url = filled(url).map(Secret::new);
        self
    }

    /// The host of the database.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// let connection = ConnectionConfig::postgres().host("db.example.com".into());
    ///
    /// assert_eq!(connection.host.as_deref(), Some("db.example.com"));
    /// ```
    pub fn host(mut self, host: String) -> Self {
        self.host = filled(host);
        self
    }

    /// The port of the database.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// assert_eq!(ConnectionConfig::postgres().port(6432).port, Some(6432));
    /// ```
    pub fn port(mut self, port: u16) -> Self {
        self.port = Some(port);
        self
    }

    /// The user and the password.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// let connection = ConnectionConfig::postgres().credentials("ana".into(), "secret".into());
    ///
    /// assert_eq!(connection.username.as_deref(), Some("ana"));
    /// ```
    pub fn credentials(mut self, username: String, password: String) -> Self {
        self.username = filled(username);
        self.password = filled(password).map(Secret::new);
        self
    }

    /// The name of the database.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// let connection = ConnectionConfig::postgres().database("orders".into());
    ///
    /// assert_eq!(connection.database.as_deref(), Some("orders"));
    /// ```
    pub fn database(mut self, database: String) -> Self {
        self.database = filled(database);
        self
    }

    /// Log each query with its time, never its values.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// assert_eq!(ConnectionConfig::postgres().debug(true).debug, Some(true));
    /// ```
    pub fn debug(mut self, debug: bool) -> Self {
        self.debug = Some(debug);
        self
    }

    /// The fewest and the most connections of the pool.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// let connection = ConnectionConfig::postgres().pool(1, 10);
    ///
    /// assert_eq!((connection.min_connections, connection.max_connections), (Some(1), Some(10)));
    /// ```
    pub fn pool(mut self, min: u32, max: u32) -> Self {
        self.min_connections = Some(min);
        self.max_connections = Some(max);
        self
    }

    /// A query that runs longer fails with `E_QUERY_TIMEOUT`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    /// use std::time::Duration;
    ///
    /// let connection = ConnectionConfig::postgres().statement_timeout(Duration::from_secs(30));
    ///
    /// assert_eq!(connection.statement_timeout, Some(Duration::from_secs(30)));
    /// ```
    pub fn statement_timeout(mut self, timeout: Duration) -> Self {
        self.statement_timeout = Some(timeout);
        self
    }

    /// How long a query waits for a free connection of the pool.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    /// use std::time::Duration;
    ///
    /// let connection = ConnectionConfig::postgres().acquire_timeout(Duration::from_secs(5));
    ///
    /// assert_eq!(connection.acquire_timeout, Some(Duration::from_secs(5)));
    /// ```
    pub fn acquire_timeout(mut self, timeout: Duration) -> Self {
        self.acquire_timeout = Some(timeout);
        self
    }

    /// How the connection uses TLS.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::{ConnectionConfig, SslMode};
    ///
    /// let connection = ConnectionConfig::postgres().ssl_mode(SslMode::Require);
    ///
    /// assert_eq!(connection.ssl_mode, Some(SslMode::Require));
    /// ```
    pub fn ssl_mode(mut self, mode: SslMode) -> Self {
        self.ssl_mode = Some(mode);
        self
    }

    /// The database is behind a pooler in transaction mode, as PgBouncer.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// assert_eq!(ConnectionConfig::postgres().pooler(true).pooler, Some(true));
    /// ```
    pub fn pooler(mut self, pooler: bool) -> Self {
        self.pooler = Some(pooler);
        self
    }

    /// Send the reads to these replicas, one after the other. Writes and transactions go
    /// to the primary, and after a write, the reads of the same request, or command, stay
    /// there.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// let connection = ConnectionConfig::postgres().read(["replica-1.example.com", "10.0.0.7:5433"]);
    ///
    /// assert_eq!(connection.read, ["replica-1.example.com", "10.0.0.7:5433"]);
    /// ```
    pub fn read<H: Into<String>>(mut self, hosts: impl IntoIterator<Item = H>) -> Self {
        self.read = hosts.into_iter().map(Into::into).collect();
        self
    }

    /// Whether the reads stay on the primary after a write of the same request, or
    /// command. `false` reads from the replicas even then, which may not have the write yet.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// let connection = ConnectionConfig::postgres().read(["replica-1.example.com"]).sticky(false);
    ///
    /// assert_eq!(connection.sticky, Some(false));
    /// ```
    pub fn sticky(mut self, sticky: bool) -> Self {
        self.sticky = Some(sticky);
        self
    }

    /// A query that takes longer is logged as a warning.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    /// use std::time::Duration;
    ///
    /// let connection = ConnectionConfig::postgres().slow_query(Duration::from_millis(500));
    ///
    /// assert_eq!(connection.slow_query, Some(Duration::from_millis(500)));
    /// ```
    pub fn slow_query(mut self, limit: Duration) -> Self {
        self.slow_query = Some(limit);
        self
    }

    /// An option of a driver of the project. A value that is not JSON is left out.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::ConnectionConfig;
    ///
    /// let connection = ConnectionConfig::new("timescale").option("chunk", "7 days");
    ///
    /// assert_eq!(connection.options["chunk"], "7 days");
    /// ```
    pub fn option(mut self, name: impl Into<String>, value: impl Serialize) -> Self {
        if let Ok(value) = serde_json::to_value(value) {
            self.options.insert(name.into(), value);
        }
        self
    }
}

/// `None` for an empty text, as a variable of `.env` that is not set.
fn filled(text: String) -> Option<String> {
    match text.is_empty() {
        true => None,
        false => Some(text),
    }
}
