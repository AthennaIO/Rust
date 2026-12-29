use std::collections::BTreeMap;

use athenna_config::{FromEnv, section};

use crate::Channel;

/// The configuration of the logs.
///
/// A channel that is not in `channels` uses the built-in one with that name, as
/// `application` or `request`, so an application logs to the terminal with no
/// configuration. The built-in channels are `default`, `stack`, `application`, `console`,
/// `request`, `exception`, `cronjob`, `queue`, `worker`, `file` and `discard`.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_config::prelude::*;
/// use athenna_logger::prelude::*;
///
/// #[config]
/// fn logging() -> Logging {
///     Logging {
///         channels: Logging::channels([
///             ("stack", Channel::stack(["application", "file"])),
///             ("application", Channel::console().level(Level::Debug).formatter("simple")),
///             ("file", Channel::file("storage/logs/athenna.log").formatter("json")),
///         ]),
///         hidden: Logging::hidden([
///             "password", "secret", "token", "api_key", "apikey", "api-key", "authorization",
///             "cookie", "signature", "secret_key", "private_key", "access_key", "document",
///         ]),
///         ..Logging::default()
///     }
/// }
///
/// let logging = Config::get::<Logging>();
///
/// assert_eq!(logging.default, "stack");
/// assert!(logging.hidden.contains(&"document".to_string()));
/// ```
#[section("logging")]
#[derive(Debug, Clone)]
pub struct Logging {
    /// The channel of `Log::info()` and of the events of `tracing` of the other crates, from
    /// `LOG_CHANNEL`.
    #[env("LOG_CHANNEL", default = "stack")]
    pub default: String,

    /// Which events of `tracing` of the other crates are written, from `LOG_LEVEL`, as
    /// `info` or `info,sqlx=warn`. The logs of `Log::` use the level of each channel.
    #[env("LOG_LEVEL", default = "info")]
    pub level: String,

    /// The channels, by name.
    #[default]
    pub channels: BTreeMap<String, Channel>,

    /// The fields whose value is written as `***`: a field whose name ends with one of
    /// these, without a difference of case, at any depth, and the same names written as
    /// `name=value` in any text, as in the query of a URL. Remove or add names here.
    #[default([
        "password",
        "secret",
        "token",
        "api_key",
        "apikey",
        "api-key",
        "authorization",
        "cookie",
        "signature",
        "secret_key",
        "private_key",
        "access_key"
    ])]
    pub hidden: Vec<String>,
}

impl Default for Logging {
    /// The configuration of the environment, as when there is no `#[config]` function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Logging;
    ///
    /// assert_eq!(Logging::default().level, "info");
    /// ```
    fn default() -> Self {
        Self::from_env()
    }
}

impl Logging {
    /// The channels of a list of names and channels.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Channel, Logging};
    ///
    /// let channels = Logging::channels([("discard", Channel::null())]);
    ///
    /// assert_eq!(channels["discard"].driver, "null");
    /// ```
    pub fn channels<Name: Into<String>>(
        channels: impl IntoIterator<Item = (Name, Channel)>,
    ) -> BTreeMap<String, Channel> {
        channels
            .into_iter()
            .map(|(name, channel)| (name.into(), channel))
            .collect()
    }

    /// The names of `hidden` of a list of texts.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Logging;
    ///
    /// let hidden = Logging::hidden(["password", "token", "document"]);
    ///
    /// assert_eq!(hidden.len(), 3);
    /// ```
    pub fn hidden<Name: Into<String>>(names: impl IntoIterator<Item = Name>) -> Vec<String> {
        names.into_iter().map(Into::into).collect()
    }
}
