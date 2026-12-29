use athenna_common::{Error, Exception};

/// What can go wrong when choosing where the logs go.
///
/// The messages have the names of the channels, drivers and formatters, never a value of
/// their configuration, such as the URL of a webhook.
///
/// # Examples
///
/// ```
/// use athenna_logger::prelude::*;
///
/// let error = Log::channel("nothing").unwrap_err();
///
/// assert!(matches!(error, LoggerError::NotImplementedConfig { .. }));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum LoggerError {
    /// `DriverFactory::create_driver()` received a name that already has a driver.
    #[error("the driver `{name}` already exists")]
    #[exception(help = "Choose another name for your driver.")]
    DriverExist {
        /// The name of the driver.
        name: String,
    },

    /// `FormatterFactory::create_formatter()` received a name that already has a formatter.
    #[error("the formatter `{name}` already exists")]
    #[exception(help = "Choose another name for your formatter.")]
    FormatterExist {
        /// The name of the formatter.
        name: String,
    },

    /// A channel uses a driver that does not exist.
    #[error("the driver `{name}` does not exist")]
    #[exception(
        help = "Use `console`, `file`, `stack` or `null`, turn on the feature of `slack`, `discord` or `telegram`, or create the driver with `DriverFactory::create_driver()`."
    )]
    NotFoundDriver {
        /// The name of the driver.
        name: String,
    },

    /// A channel uses a formatter that does not exist.
    #[error("the formatter `{name}` does not exist")]
    #[exception(
        help = "Use `cli`, `json`, `none`, `simple`, `message` or `request`, or create the formatter with `FormatterFactory::create_formatter()`."
    )]
    NotFoundFormatter {
        /// The name of the formatter.
        name: String,
    },

    /// The channel is not in `logging.channels`.
    #[error("the channel `{channel}` is not in the configuration `logging.channels`")]
    #[exception(
        help = "Add the channel to `logging.channels`, or use `Log::channel_or_vanilla()`."
    )]
    NotImplementedConfig {
        /// The name of the channel.
        channel: String,
    },

    /// A `stack` has itself among its channels, directly or through another stack.
    #[error("the stack has the channel `{channel}` inside itself")]
    #[exception(help = "Remove the channel from the `channels` of its stack.")]
    StackLoop {
        /// The name of the channel.
        channel: String,
    },

    /// A channel does not have an option that its driver needs, as the URL of `slack`.
    #[error("a channel of the driver `{driver}` has no `{option}`")]
    #[exception(help = "Add the option to the channel, as `Channel::slack(url)`.")]
    MissingOption {
        /// The name of the driver.
        driver: String,
        /// The name of the option.
        option: &'static str,
    },

    /// `LOG_LEVEL` is not a filter, such as `info` or `info,sqlx=warn`.
    #[error("`LOG_LEVEL` is not a filter: {reason}")]
    #[exception(
        help = "Write `trace`, `debug`, `info`, `warn`, `error` or `off`, and the level of each crate after it: `info,sqlx=warn`."
    )]
    InvalidFilter {
        /// Why.
        reason: String,
    },
}
