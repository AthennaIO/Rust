use std::time::Duration;

use athenna_config::{FromEnv, section};

/// The section `websocket` of the configuration, for the connections that the application
/// answers. A route changes its own with `.origins()` and the others.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// Config::set("websocket.origins", vec!["https://app.example.com"])?;
///
/// assert_eq!(Config::get::<WebSocketConfig>().max_message_size, 64 * 1024);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section("websocket")]
#[derive(Debug, Clone)]
pub struct WebSocketConfig {
    /// The other sites whose pages may connect: `*` for any, an origin, as
    /// `https://app.example.com`, or a pattern, as `https://*.example.com`. The pages of the
    /// application itself always may.
    #[default]
    pub origins: Vec<String>,

    /// The biggest message that a client may send, in bytes. A bigger one closes the
    /// connection with the code 1009.
    #[default(64 * 1024)]
    pub max_message_size: usize,

    /// How often a quiet connection is checked. Two checks without an answer close it.
    #[default(Duration::from_secs(30))]
    pub ping_interval: Duration,

    /// How many connections this server keeps open. Past them, a new one answers 503.
    #[default]
    pub max_connections: Option<usize>,

    /// Where the socket of the channels answers. The library of the browser uses the same
    /// path when nobody changes it.
    #[default("/websocket".to_string())]
    pub path: String,

    /// How many channels a connection may be in.
    #[default(100)]
    pub max_channels: usize,

    /// How many messages a connection of the channels may send in a second. The ones past
    /// them are dropped, and the client receives an error.
    #[default(100)]
    pub max_messages_per_second: usize,

    /// The store of the cache, as `redis`, that connects the channels of many servers. Without
    /// it, or with a store in memory, they live in this server alone.
    #[env("WEBSOCKET_STORE")]
    pub store: Option<String>,
}

impl Default for WebSocketConfig {
    /// The configuration without a `#[config]` function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_websocket::prelude::*;
    ///
    /// assert_eq!(WebSocketConfig::default().max_connections, None);
    /// ```
    fn default() -> Self {
        Self::from_env()
    }
}
