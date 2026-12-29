use std::panic::Location;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use athenna_common::__private::with_exposed_secrets;
use serde::Serialize;
use serde_json::{Map, Value};
use tracing_subscriber::{Layer, Registry};

use crate::driver::transport;
use crate::hide::Hider;
use crate::layer::{inside_logger, is_inside_logger};
use crate::registry::{self, Drivers, State};
use crate::{Channel, Driver, Level, LoggerError, Message, Stream};

/// The channels a logger writes to.
#[derive(Clone)]
enum Target {
    /// A channel of the configuration, found on each log, so a change of the configuration
    /// is seen.
    Named {
        key: Arc<str>,
        name: Arc<str>,
        or_vanilla: bool,
    },
    /// A channel that is not in the configuration, built when the logger was created.
    Built {
        channel: Arc<Channel>,
        driver: Arc<dyn Driver>,
    },
}

/// Writes logs to one channel, with the fields of [`Logger::create()`]. It is cheap to
/// clone, so a service may keep one.
///
/// [`Log`] has the same methods for the default channel.
///
/// # Examples
///
/// ```
/// use athenna_logger::prelude::*;
/// use serde_json::json;
///
/// let log = Log::create(json!({ "namespace": "Orders" }));
///
/// log.info(json!({ "msg": "Order shipped", "id": 7 }));
/// ```
#[derive(Clone)]
pub struct Logger {
    target: Target,
    defaults: Option<Arc<Map<String, Value>>>,
    options: Option<Arc<Channel>>,
}

impl std::fmt::Debug for Logger {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let channel = match &self.target {
            Target::Named { name, .. } => name.to_string(),
            Target::Built { channel, .. } => channel.driver.clone(),
        };

        formatter
            .debug_struct("Logger")
            .field("channel", &channel)
            .field("defaults", &self.defaults)
            .finish_non_exhaustive()
    }
}

impl Default for Logger {
    /// The logger of `logging.default`, or of the built-in channel with that name when it
    /// is not in the configuration.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Logger;
    ///
    /// Logger::default().info("Order shipped");
    /// ```
    fn default() -> Self {
        DEFAULT.clone()
    }
}

static DEFAULT: LazyLock<Logger> = LazyLock::new(|| Logger::named("default", true, None, None));

macro_rules! levels {
    ($($level:ident: $variant:ident, $what:literal;)*) => {
        impl Logger {
            $(
                #[doc = concat!("Write a log of `", stringify!($level), "`: ", $what)]
                ///
                /// It receives a text, or anything that serde writes as JSON, as `json!()`.
                /// The fields of an object go at the top of the JSON line.
                ///
                /// # Examples
                ///
                /// ```
                /// use athenna_logger::prelude::*;
                /// use serde_json::json;
                ///
                /// let log = Log::create(json!({ "namespace": "Orders" }));
                ///
                #[doc = concat!("log.", stringify!($level), "(\"Order shipped\");")]
                #[doc = concat!("log.", stringify!($level), "(json!({ \"msg\": \"Order shipped\", \"id\": 7 }));")]
                /// ```
                #[track_caller]
                pub fn $level(&self, message: impl Serialize) {
                    self.log(Level::$variant, message, Location::caller());
                }
            )*
        }

        impl Log {
            $(
                #[doc = concat!("Write a log of `", stringify!($level), "` in the default channel: ", $what)]
                ///
                /// It receives a text, or anything that serde writes as JSON, as `json!()`.
                /// The fields of an object go at the top of the JSON line.
                ///
                /// # Examples
                ///
                /// ```
                /// use athenna_logger::prelude::*;
                /// use serde_json::json;
                ///
                #[doc = concat!("Log::", stringify!($level), "(\"Order shipped\");")]
                #[doc = concat!("Log::", stringify!($level), "(json!({ \"msg\": \"Order shipped\", \"id\": 7 }));")]
                /// ```
                #[track_caller]
                pub fn $level(message: impl Serialize) {
                    DEFAULT.log(Level::$variant, message, Location::caller());
                }
            )*
        }
    };
}

levels! {
    trace: Trace, "each step of the code, to follow it.";
    debug: Debug, "what helps to find a problem.";
    info: Info, "what happened.";
    success: Success, "something that went well.";
    warn: Warn, "something that may be a problem.";
    error: Error, "something that failed. Write an `Exception` with `json!({ \"error\": error.to_log() })`.";
    fatal: Fatal, "something that stops the application.";
}

impl Logger {
    fn named(
        name: &str,
        or_vanilla: bool,
        defaults: Option<Arc<Map<String, Value>>>,
        options: Option<Arc<Channel>>,
    ) -> Self {
        let options_key = options
            .as_ref()
            .map(|options| with_exposed_secrets(|| serde_json::to_string(&**options)))
            .and_then(Result::ok)
            .unwrap_or_default();

        Self {
            target: Target::Named {
                key: format!("{name}\u{0}{or_vanilla}\u{0}{options_key}").into(),
                name: name.into(),
                or_vanilla,
            },
            defaults,
            options,
        }
    }

    fn built(&self, channel: Channel) -> Result<Self, LoggerError> {
        let state = registry::state();
        let options = self.options.as_deref();
        let built = match options {
            Some(options) => channel.under(options),
            None => channel.clone(),
        };
        let driver = registry::build(&state, &built, &mut Vec::new())?;

        Ok(Self {
            target: Target::Built {
                channel: Arc::new(channel),
                driver,
            },
            defaults: self.defaults.clone(),
            options: self.options.clone(),
        })
    }

    fn driver<'a>(
        &'a self,
        state: &State,
        drivers: &'a mut Drivers,
    ) -> Option<&'a Arc<dyn Driver>> {
        match &self.target {
            Target::Named {
                key,
                name,
                or_vanilla,
            } => match drivers.get(state, key, |state| {
                state.resolve(name, *or_vanilla, self.options.as_deref())
            })? {
                Ok(driver) => Some(driver),
                Err(error) => {
                    state.report_once(key, error);

                    None
                }
            },
            Target::Built { driver, .. } => Some(driver),
        }
    }

    fn log(&self, level: Level, message: impl Serialize, location: &Location<'_>) {
        // A log written by a driver, as one of the project, would be written forever.
        if is_inside_logger() {
            return;
        }

        registry::with_state(|state, drivers| {
            let Some(driver) = self.driver(state, drivers) else {
                return;
            };

            if !driver.accepts(level) {
                return;
            }

            let location = format!("{}:{}", location.file(), location.line());
            let message = Message::build(
                level,
                &message,
                self.defaults.clone(),
                Some(location),
                &state.hider,
            );

            inside_logger(|| transport(driver.as_ref(), &message));
        });
    }

    /// A logger of the same channel, with fields that every log of it has in its JSON, as
    /// the name of the class.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    /// use serde_json::json;
    ///
    /// let log = Log::channel_or_vanilla("worker").create(json!({ "namespace": "Billing" }));
    ///
    /// log.info("Invoice sent");
    /// ```
    pub fn create(&self, defaults: impl Serialize) -> Logger {
        let defaults = match serde_json::to_value(defaults) {
            Ok(Value::Object(mut defaults)) => {
                registry::state().hider.map(&mut defaults);

                Some(Arc::new(defaults))
            }
            _ => None,
        };

        Self {
            defaults,
            ..self.clone()
        }
    }

    /// A logger of a channel of `logging.channels`. `default` is the channel of
    /// `logging.default`.
    ///
    /// # Errors
    ///
    /// [`LoggerError::NotImplementedConfig`] when the channel is not in the configuration,
    /// and the other errors of [`LoggerError`] when the channel cannot be built, as one
    /// with a driver that does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// let error = Logger::default().channel("nothing").unwrap_err();
    ///
    /// assert!(matches!(error, LoggerError::NotImplementedConfig { .. }));
    /// ```
    pub fn channel(&self, name: &str) -> Result<Logger, LoggerError> {
        let logger = Self::named(name, false, self.defaults.clone(), self.options.clone());
        let state = registry::state();

        if let Target::Named { key, .. } = &logger.target {
            state.driver(key, |state| {
                state.resolve(name, false, logger.options.as_deref())
            })?;
        }

        Ok(logger)
    }

    /// A logger of a channel of `logging.channels`, or of the built-in channel with that
    /// name when it is not there, as `request` or `exception`. Any other name uses the
    /// `console`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// Logger::default().channel_or_vanilla("exception").error("It failed");
    /// ```
    pub fn channel_or_vanilla(&self, name: &str) -> Logger {
        Self::named(name, true, self.defaults.clone(), self.options.clone())
    }

    /// A logger of a channel that is not in the configuration.
    ///
    /// # Errors
    ///
    /// The errors of [`LoggerError`] when the channel cannot be built, as one with a driver
    /// or a formatter that does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// let log = Logger::default().vanilla(Channel::console().formatter("cli")).unwrap();
    ///
    /// log.info("Order shipped");
    /// ```
    pub fn vanilla(&self, channel: Channel) -> Result<Logger, LoggerError> {
        self.built(channel)
    }

    /// A new logger of a channel that is not in the configuration, without the fields and
    /// the options of this one.
    ///
    /// # Errors
    ///
    /// The errors of [`LoggerError`] when the channel cannot be built.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// let log = Logger::default().standalone(Channel::console()).unwrap();
    ///
    /// log.info("Order shipped");
    /// ```
    pub fn standalone(&self, channel: Channel) -> Result<Logger, LoggerError> {
        Log::standalone(channel)
    }

    /// The same logger with other options. With an error, as a formatter that does not
    /// exist, the logger keeps what it had and the error goes to the terminal.
    fn with_options(&self, change: impl FnOnce(Channel) -> Channel) -> Logger {
        let options = change(self.options.as_deref().cloned().unwrap_or_default());
        let options = Some(Arc::new(options));

        match &self.target {
            Target::Named {
                name, or_vanilla, ..
            } => Self::named(name, *or_vanilla, self.defaults.clone(), options),
            Target::Built { channel, .. } => {
                let logger = Self {
                    options,
                    ..self.clone()
                };

                logger
                    .built(Channel::clone(channel))
                    .unwrap_or_else(|error| {
                        crate::driver::report(&error.to_string());

                        self.clone()
                    })
            }
        }
    }
}

macro_rules! options {
    ($($(#[$doc:meta])* $name:ident($($argument:ident: $kind:ty),*) = $example:literal;)*) => {
        impl Logger {
            $(
                $(#[$doc])*
                ///
                /// It replaces the option of the channel, and of each channel of a `stack`.
                ///
                /// # Examples
                ///
                /// ```
                /// use athenna_logger::prelude::*;
                ///
                #[doc = concat!("Log::config().", stringify!($name), "(", $example, ").info(\"Order shipped\");")]
                /// ```
                pub fn $name(&self, $($argument: $kind),*) -> Logger {
                    self.with_options(|channel| channel.$name($($argument),*))
                }
            )*
        }
    };
}

options! {
    /// The same logger, writing from this level up.
    level(level: Level) = "Level::Trace";
    /// The same logger, with another formatter, as `json`.
    formatter(name: impl Into<String>) = "\"json\"";
    /// The same logger, writing every level to one stream of the terminal.
    stream(stream: Stream) = "Stream::Stderr";
    /// The same logger, with the formatter `message` writing a value as JSON.
    as_json() = "";
    /// The same logger, without colors.
    clean() = "";
    /// The same logger, with the formatter `message` writing the text as it came.
    without_parsers() = "";
    /// The same logger, with the emoji of the formatter `message` in place of the one of
    /// the level.
    custom_emoji(emoji: impl Into<String>) = "\"📦\"";
    /// The same logger, with the name of the author of a webhook of Discord.
    username(username: impl Into<String>) = "\"Athenna\"";
    /// The same logger, with the mode of Telegram for its text, as `HTML`.
    parse_mode(mode: impl Into<String>) = "\"HTML\"";
    /// The same logger, with an option of a driver of the project, which it reads with
    /// [`Channel::read_option()`].
    option(name: impl Into<String>, value: impl serde::Serialize) = "\"region\", \"sa-east-1\"";
}

/// Write the log of an event of `tracing` in the default channel.
pub(crate) fn write_event(level: Level, message: impl FnOnce(&Hider) -> Message) {
    // `with_state()` runs its function once.
    let mut message = Some(message);

    registry::with_state(|state, drivers| {
        let Some(driver) = DEFAULT.driver(state, drivers) else {
            return;
        };

        if driver.accepts(level)
            && let Some(message) = message.take()
        {
            let message = message(&state.hider);

            inside_logger(|| transport(driver.as_ref(), &message));
        }
    });
}

/// Writes logs: in the default channel, `logging.default`, or in the channel of
/// [`Log::channel()`].
///
/// A log never waits: the terminal is written at once, and a file or a webhook receives it
/// from a thread of its own. [`Log::flush()`] waits for them.
///
/// # Examples
///
/// ```
/// use athenna_logger::prelude::*;
/// use serde_json::json;
///
/// Log::info("Order shipped");
/// Log::error(json!({ "msg": "The payment failed", "order": 7 }));
///
/// let log = Log::create(json!({ "namespace": "Orders" }));
///
/// log.success("Order shipped");
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Log;

impl Log {
    /// A logger of the default channel, with fields that every log of it has in its JSON,
    /// as the name of the class.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    /// use serde_json::json;
    ///
    /// let log = Log::create(json!({ "namespace": "Orders" }));
    ///
    /// log.info("Order shipped");
    /// ```
    pub fn create(defaults: impl Serialize) -> Logger {
        DEFAULT.create(defaults)
    }

    /// A logger of a channel of `logging.channels`. `default` is the channel of
    /// `logging.default`.
    ///
    /// # Errors
    ///
    /// [`LoggerError::NotImplementedConfig`] when the channel is not in the configuration,
    /// and the other errors of [`LoggerError`] when the channel cannot be built.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_logger::prelude::*;
    ///
    /// # fn main() -> Result<(), LoggerError> {
    /// Log::channel("audit")?.info("The plan of the company changed");
    /// # Ok(())
    /// # }
    /// ```
    pub fn channel(name: &str) -> Result<Logger, LoggerError> {
        DEFAULT.channel(name)
    }

    /// A logger of a channel of `logging.channels`, or of the built-in channel with that
    /// name when it is not there, as `request` or `exception`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// Log::channel_or_vanilla("exception").error("It failed");
    /// ```
    pub fn channel_or_vanilla(name: &str) -> Logger {
        DEFAULT.channel_or_vanilla(name)
    }

    /// A logger of a channel that is not in the configuration.
    ///
    /// # Errors
    ///
    /// The errors of [`LoggerError`] when the channel cannot be built, as one with a driver
    /// or a formatter that does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// # fn main() -> Result<(), LoggerError> {
    /// Log::vanilla(Channel::console().formatter("cli"))?.info("Order shipped");
    /// # Ok(())
    /// # }
    /// ```
    pub fn vanilla(channel: Channel) -> Result<Logger, LoggerError> {
        DEFAULT.vanilla(channel)
    }

    /// A new logger of a channel that is not in the configuration.
    ///
    /// # Errors
    ///
    /// The errors of [`LoggerError`] when the channel cannot be built.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// # fn main() -> Result<(), LoggerError> {
    /// Log::standalone(Channel::console().level(Level::Trace))?.trace("Each step");
    /// # Ok(())
    /// # }
    /// ```
    pub fn standalone(channel: Channel) -> Result<Logger, LoggerError> {
        Logger::named("default", true, None, None).built(channel)
    }

    /// The logger of the default channel, to change its options.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// Log::config().level(Level::Trace).formatter("json").trace("Each step");
    /// ```
    pub fn config() -> Logger {
        DEFAULT.clone()
    }

    /// Wait until the files and the webhooks have every log written before, for up to 10
    /// seconds each. The application calls it when it stops, and a test may call it
    /// before it reads a file of logs.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// Log::info("Order shipped");
    /// Log::flush();
    /// ```
    pub fn flush() {
        let wait = Duration::from_secs(10);

        crate::writer::flush(wait);

        #[cfg(feature = "webhook")]
        crate::webhook::flush(wait);
    }

    /// Add a layer of `tracing` to the subscriber that [`LoggerProvider`](crate::LoggerProvider)
    /// installs when the application starts, as the one of OpenTelemetry of the package
    /// `otel`. A layer added after the start is not used.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Log;
    /// use tracing_subscriber::filter::LevelFilter;
    ///
    /// Log::add_layer(LevelFilter::INFO);
    /// ```
    pub fn add_layer(layer: impl Layer<Registry> + Send + Sync + 'static) {
        crate::layer::add_layer(layer);
    }
}
