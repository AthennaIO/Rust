use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use athenna_common::Secret;
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::{Client, Cmd, FromRedisValue, Script};
use url::Url;

use crate::{CacheError, Driver, StoreConfig};

/// How long a connection to Redis may take.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(3);

/// How long a command may wait for its answer, so a Redis that hangs never hangs a request.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);

/// How many keys `truncate()` deletes at a time.
const SCAN_COUNT: usize = 500;

/// The connections, by the URL of the server and its database, so the stores of the same
/// database share one, whatever their other options.
static CONNECTIONS: LazyLock<Mutex<HashMap<String, ConnectionManager>>> =
    LazyLock::new(Default::default);

/// Deletes the lock only when its owner holds it.
const RELEASE: &str = r#"
if redis.call("get", KEYS[1]) == ARGV[1] then
    return redis.call("del", KEYS[1])
end
return 0
"#;

/// Keeps the values in Redis, or Valkey, for a store `redis`. It needs the feature `redis`.
///
/// The keys are `prefix:key` when the store has a `prefix`. A text is kept as it is and
/// any other value as JSON, so a script of Lua reads them. The connection opens on the
/// first command, is shared by the stores of the same database, and comes back by itself
/// after Redis restarts: while Redis is down, each command fails in 3 seconds at most, and
/// the application keeps running.
///
/// # Examples
///
/// ```
/// use athenna_cache::{RedisDriver, StoreConfig};
///
/// let store = StoreConfig::redis("redis://localhost:6379/2".into()).prefix("app".into());
/// let driver = RedisDriver::new("redis", &store).unwrap();
///
/// assert_eq!(driver.key("users:1"), "app:users:1");
/// assert_eq!(driver.database(), 2);
/// ```
pub struct RedisDriver {
    client: Client,
    url: Secret<String>,
    prefix: Option<String>,
    database: u32,
}

impl std::fmt::Debug for RedisDriver {
    /// The prefix and the database, never the URL, which may have a password.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RedisDriver")
            .field("prefix", &self.prefix)
            .field("database", &self.database)
            .finish_non_exhaustive()
    }
}

impl RedisDriver {
    /// The driver of a store. It never connects: the first command does.
    ///
    /// The URL is `url`, or the one of `host` (`127.0.0.1` when it has none), `port`,
    /// `username`, `password` and `protocol`. The database is `database`, or the one of the
    /// path of the URL, or of its query `?database=1`, or 0.
    ///
    /// # Errors
    ///
    /// Fails with [`CacheError::InvalidOption`] when the URL or the database is not valid.
    /// The error never has the URL, which may have a password.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{RedisDriver, StoreConfig};
    ///
    /// assert!(RedisDriver::new("redis", &StoreConfig::redis("redis://localhost:6379".into())).is_ok());
    /// assert!(RedisDriver::new("redis", &StoreConfig::redis("not a url".into())).is_err());
    /// ```
    pub fn new(store: &str, config: &StoreConfig) -> Result<Self, CacheError> {
        let invalid = |option: &'static str, reason: &str| CacheError::InvalidOption {
            store: store.to_string(),
            option,
            reason: reason.to_string(),
        };
        let mut url = match &config.url {
            Some(url) => Url::parse(url.expose()).map_err(|_| invalid("url", "it is not a URL"))?,
            None => url_of(config).ok_or_else(|| invalid("host", "it is not a host"))?,
        };
        let from_path = url.path().trim_start_matches('/').to_string();
        let from_query = url
            .query_pairs()
            .find(|(name, _)| name == "database")
            .map(|(_, value)| value.to_string());
        let database = match config.database {
            Some(database) => database,
            None => [from_path, from_query.unwrap_or_default()]
                .into_iter()
                .find(|text| !text.is_empty())
                .map(|text| text.parse::<u32>())
                .transpose()
                .map_err(|_| invalid("database", "it is not a number"))?
                .unwrap_or(0),
        };
        let query: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(name, _)| name != "database")
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();

        url.set_path(&format!("/{database}"));
        url.set_query(None);

        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }

        let client = Client::open(url.as_str())
            .map_err(|_| invalid("url", "it is not a URL of Redis or Valkey"))?;

        Ok(Self {
            client,
            url: Secret::new(url.to_string()),
            prefix: config
                .prefix
                .as_deref()
                .map(|prefix| prefix.trim_end_matches(':').to_string())
                .filter(|prefix| !prefix.is_empty()),
            database,
        })
    }

    /// The key that Redis keeps: `prefix:key` when the store has a prefix. A script of Lua
    /// uses it to reach the keys of the store.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{RedisDriver, StoreConfig};
    ///
    /// let driver = RedisDriver::new("redis", &StoreConfig::redis("redis://localhost".into())).unwrap();
    ///
    /// assert_eq!(driver.key("users:1"), "users:1");
    /// ```
    pub fn key(&self, key: &str) -> String {
        match &self.prefix {
            Some(prefix) => format!("{prefix}:{key}"),
            None => key.to_string(),
        }
    }

    /// The number of the database of the store.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_cache::{RedisDriver, StoreConfig};
    ///
    /// let store = StoreConfig::redis("redis://localhost?database=3".into());
    ///
    /// assert_eq!(RedisDriver::new("redis", &store).unwrap().database(), 3);
    /// ```
    pub fn database(&self) -> u32 {
        self.database
    }

    /// The connection of the store, for what the cache does not do, as a script of Lua.
    /// The stores of the same database share it, and it comes back by itself after Redis
    /// restarts. Use [`RedisDriver::key()`] to reach the keys of the store.
    ///
    /// # Errors
    ///
    /// It never fails: it returns a `Result` as the other methods of the driver.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_cache::prelude::*;
    /// use athenna_cache::RedisDriver;
    ///
    /// # async fn run() -> Result<(), athenna_common::Exception> {
    /// let store = Cache::store("redis")?;
    ///
    /// if let Some(driver) = store.driver::<RedisDriver>() {
    ///     let mut connection = driver.client().await?;
    ///     let size: u64 = athenna_cache::redis::cmd("LLEN")
    ///         .arg(driver.key("jobs"))
    ///         .query_async(&mut connection)
    ///         .await?;
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn client(&self) -> Result<ConnectionManager, CacheError> {
        let mut connections = CONNECTIONS.lock().unwrap_or_else(PoisonError::into_inner);

        if let Some(connection) = connections.get(self.url.expose()) {
            return Ok(connection.clone());
        }

        // One try: a server that never answers fails a command in `CONNECTION_TIMEOUT`, and
        // the next command tries again.
        let config = ConnectionManagerConfig::new()
            .set_connection_timeout(Some(CONNECTION_TIMEOUT))
            .set_response_timeout(Some(RESPONSE_TIMEOUT))
            .set_number_of_retries(0);
        let connection =
            ConnectionManager::new_lazy_with_config(self.client.clone(), config).map_err(failed)?;

        connections.insert(self.url.expose().clone(), connection.clone());
        Ok(connection)
    }

    /// Hear a channel of Redis, in a connection of its own. `athenna-websocket` uses it.
    #[doc(hidden)]
    pub async fn listen(&self, channel: &str) -> Result<redis::aio::PubSub, CacheError> {
        let mut connection = self.client.get_async_pubsub().await.map_err(failed)?;

        connection.subscribe(channel).await.map_err(failed)?;
        Ok(connection)
    }

    /// Run a command in the connection of the store.
    async fn run<T: FromRedisValue>(&self, command: &Cmd) -> Result<T, CacheError> {
        let mut connection = self.client().await?;

        command.query_async(&mut connection).await.map_err(failed)
    }

    /// `SET key value`, with the TTL in milliseconds.
    fn set_command(&self, key: &str, value: String, ttl: Option<Duration>) -> Cmd {
        let mut command = redis::cmd("SET");

        command.arg(self.key(key)).arg(value);

        if let Some(ttl) = ttl {
            command.arg("PX").arg(ttl.as_millis().max(1) as u64);
        }

        command
    }
}

impl Driver for RedisDriver {
    async fn get(&self, key: &str) -> Result<Option<String>, CacheError> {
        self.run(redis::cmd("GET").arg(self.key(key))).await
    }

    async fn has(&self, key: &str) -> Result<bool, CacheError> {
        self.run(redis::cmd("EXISTS").arg(self.key(key))).await
    }

    async fn set(&self, key: &str, value: String, ttl: Option<Duration>) -> Result<(), CacheError> {
        self.run(&self.set_command(key, value, ttl)).await
    }

    async fn add(
        &self,
        key: &str,
        value: String,
        ttl: Option<Duration>,
    ) -> Result<bool, CacheError> {
        let mut command = self.set_command(key, value, ttl);
        let answer: Option<String> = self.run(command.arg("NX")).await?;

        Ok(answer.is_some())
    }

    async fn pull(&self, key: &str) -> Result<Option<String>, CacheError> {
        self.run(redis::cmd("GETDEL").arg(self.key(key))).await
    }

    async fn delete(&self, key: &str) -> Result<(), CacheError> {
        self.run(redis::cmd("DEL").arg(self.key(key))).await
    }

    async fn truncate(&self) -> Result<(), CacheError> {
        let pattern = match &self.prefix {
            Some(prefix) => format!("{}:*", escape(prefix)),
            None => "*".to_string(),
        };
        let mut cursor = 0_u64;

        loop {
            let (next, keys): (u64, Vec<String>) = self
                .run(
                    redis::cmd("SCAN")
                        .arg(cursor)
                        .arg("MATCH")
                        .arg(&pattern)
                        .arg("COUNT")
                        .arg(SCAN_COUNT),
                )
                .await?;

            if !keys.is_empty() {
                self.run::<()>(redis::cmd("DEL").arg(keys)).await?;
            }

            if next == 0 {
                return Ok(());
            }

            cursor = next;
        }
    }

    async fn release_lock(&self, name: &str, owner: &str) -> Result<bool, CacheError> {
        let mut connection = self.client().await?;
        let deleted: u64 = Script::new(RELEASE)
            .key(self.key(name))
            .arg(owner)
            .invoke_async(&mut connection)
            .await
            .map_err(failed)?;

        Ok(deleted > 0)
    }

    async fn close(&self) -> Result<(), CacheError> {
        CONNECTIONS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(self.url.expose());
        Ok(())
    }
}

/// The URL of `host`, `port`, `username`, `password` and `protocol`.
fn url_of(config: &StoreConfig) -> Option<Url> {
    let protocol = config.protocol.as_deref().unwrap_or("redis");
    let host = config.host.as_deref().unwrap_or("127.0.0.1");
    let port = config.port.unwrap_or(6379);
    let mut url = Url::parse(&format!("{protocol}://{host}:{port}")).ok()?;

    if let Some(username) = &config.username {
        url.set_username(username).ok()?;
    }

    if let Some(password) = config.password.as_ref().map(Secret::expose) {
        url.set_password(Some(password)).ok()?;
    }

    Some(url)
}

/// The prefix with the characters of a pattern of `SCAN` escaped, so `app` never matches
/// `app2:...` and a `*` of the prefix matches only itself.
fn escape(prefix: &str) -> String {
    prefix.chars().fold(String::new(), |mut escaped, char| {
        if matches!(char, '*' | '?' | '[' | ']' | '\\') {
            escaped.push('\\');
        }

        escaped.push(char);
        escaped
    })
}

/// The error of Redis, which never has the URL of the store.
fn failed(error: redis::RedisError) -> CacheError {
    tracing::warn!(kind = ?error.kind(), "Redis failed");

    CacheError::Redis {
        reason: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_matches_only_the_prefix() {
        assert_eq!(escape("app"), "app");
        assert_eq!(escape("a*b?[c]\\"), "a\\*b\\?\\[c\\]\\\\");
    }
}
