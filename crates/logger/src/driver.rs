use std::collections::BTreeMap;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, LazyLock, RwLock};

use crate::{Channel, Level, LoggerError, Message, Stream};

/// Where the logs of a channel go: the terminal, a file, a webhook.
///
/// The level of the channel is checked before, so `transport()` only receives the logs that
/// the channel writes. It must not block: a driver that sends the logs over the network
/// hands them to a thread of its own.
///
/// A driver of the project is registered with [`DriverFactory::create_driver()`], and a
/// channel uses it by its name.
///
/// # Examples
///
/// ```
/// use std::sync::Mutex;
///
/// use athenna_logger::prelude::*;
///
/// static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
///
/// struct Memory {
///     channel: Channel,
/// }
///
/// impl Driver for Memory {
///     fn transport(&self, message: &Message) {
///         LINES.lock().unwrap().push(self.channel.format(message, true));
///     }
/// }
///
/// DriverFactory::create_driver("memory", |channel| Memory { channel }).unwrap();
///
/// let log = Log::vanilla(Channel::new("memory").formatter("cli")).unwrap();
///
/// log.info("Paid");
/// log.debug("Not written, the level of the channel is info");
///
/// assert_eq!(*LINES.lock().unwrap(), ["[  info  ] Paid"]);
/// ```
pub trait Driver: Send + Sync + 'static {
    /// Write or send one log.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// let driver = DriverFactory::fabricate_vanilla(Channel::null()).unwrap();
    ///
    /// driver.transport(&Message::new(Level::Info, "Not written anywhere"));
    /// ```
    fn transport(&self, message: &Message);

    /// Whether the driver writes a log of this level. The drivers of the framework answer
    /// it with the level of their channel, so a driver of the project does not need to.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// let driver = DriverFactory::fabricate_vanilla(Channel::null().level(Level::Warn)).unwrap();
    ///
    /// assert!(driver.accepts(Level::Error));
    /// assert!(!driver.accepts(Level::Info));
    /// ```
    fn accepts(&self, level: Level) -> bool {
        let _ = level;

        true
    }
}

type Build = Arc<dyn Fn(Channel) -> Arc<dyn Driver> + Send + Sync>;

/// How the factory creates the driver of a channel.
#[derive(Clone)]
pub(crate) enum Maker {
    /// The `stack`, which the registry builds, because it needs the other channels.
    Stack,
    /// Any other driver.
    Build(Build),
}

static DRIVERS: LazyLock<RwLock<BTreeMap<String, Maker>>> = LazyLock::new(|| {
    let mut drivers: BTreeMap<String, Maker> = BTreeMap::new();

    drivers.insert("stack".into(), Maker::Stack);
    drivers.insert("console".into(), build(|channel| Console { channel }));
    drivers.insert("null".into(), build(|_| Null));
    drivers.insert("file".into(), build(crate::writer::File::new));
    #[cfg(feature = "otel")]
    drivers.insert("otel".into(), build(crate::otel::Otel::new));

    #[cfg(feature = "slack")]
    drivers.insert("slack".into(), build(crate::webhook::Webhook::slack));
    #[cfg(feature = "discord")]
    drivers.insert("discord".into(), build(crate::webhook::Webhook::discord));
    #[cfg(feature = "telegram")]
    drivers.insert("telegram".into(), build(crate::webhook::Webhook::telegram));

    RwLock::new(drivers)
});

fn build<D: Driver>(make: impl Fn(Channel) -> D + Send + Sync + 'static) -> Maker {
    Maker::Build(Arc::new(move |channel| Arc::new(make(channel))))
}

fn drivers() -> std::sync::RwLockReadGuard<'static, BTreeMap<String, Maker>> {
    DRIVERS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn maker(name: &str) -> Option<Maker> {
    drivers().get(name).cloned()
}

/// The drivers that a channel may use.
///
/// # Examples
///
/// ```
/// use athenna_logger::DriverFactory;
///
/// assert!(DriverFactory::available_drivers().contains(&"console".to_string()));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct DriverFactory;

impl DriverFactory {
    /// The names of the drivers: `console`, `file`, `null` and `stack`, the ones of the
    /// features `otel`, `slack`, `discord` and `telegram`, and the ones of the project.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::DriverFactory;
    ///
    /// let names = DriverFactory::available_drivers();
    ///
    /// assert!(names.contains(&"stack".to_string()));
    /// ```
    pub fn available_drivers() -> Vec<String> {
        drivers().keys().cloned().collect()
    }

    /// The driver of a channel of `logging.channels`. `default` is the channel of
    /// `logging.default`.
    ///
    /// # Errors
    ///
    /// [`LoggerError::NotImplementedConfig`] when the channel is not in the configuration,
    /// and the errors of [`DriverFactory::fabricate_vanilla()`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// assert!(DriverFactory::fabricate("nothing").is_err());
    /// ```
    pub fn fabricate(channel: &str) -> Result<Arc<dyn Driver>, LoggerError> {
        let state = crate::registry::state();
        let config = Self::get_channel_config(channel)?;

        crate::registry::build(&state, &config, &mut vec![channel.to_string()])
    }

    /// The driver of a channel that is not in the configuration.
    ///
    /// # Errors
    ///
    /// [`LoggerError::NotFoundDriver`] or [`LoggerError::NotFoundFormatter`] when the driver
    /// or the formatter does not exist, and [`LoggerError::MissingOption`] when the driver
    /// needs an option that the channel does not have, as the URL of `slack`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// let driver = DriverFactory::fabricate_vanilla(Channel::null()).unwrap();
    ///
    /// driver.transport(&Message::new(Level::Info, "Not written anywhere"));
    /// ```
    pub fn fabricate_vanilla(channel: Channel) -> Result<Arc<dyn Driver>, LoggerError> {
        let state = crate::registry::state();

        crate::registry::build(&state, &channel, &mut Vec::new())
    }

    /// Add a driver, which the channels use by its name. The function receives the channel
    /// and creates the driver, once for each channel.
    ///
    /// # Errors
    ///
    /// [`LoggerError::DriverExist`] when a driver already has that name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// struct Nothing;
    ///
    /// impl Driver for Nothing {
    ///     fn transport(&self, _: &Message) {}
    /// }
    ///
    /// DriverFactory::create_driver("nothing", |_| Nothing).unwrap();
    ///
    /// assert!(DriverFactory::create_driver("nothing", |_| Nothing).is_err());
    /// ```
    pub fn create_driver<D: Driver>(
        name: &str,
        make: impl Fn(Channel) -> D + Send + Sync + 'static,
    ) -> Result<(), LoggerError> {
        let mut drivers = DRIVERS
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if drivers.contains_key(name) {
            return Err(LoggerError::DriverExist { name: name.into() });
        }

        drivers.insert(name.into(), build(make));
        drop(drivers);
        crate::registry::changed();

        Ok(())
    }

    /// The options of a channel of `logging.channels`. `default` is the channel of
    /// `logging.default`.
    ///
    /// # Errors
    ///
    /// [`LoggerError::NotImplementedConfig`] when the channel is not in the configuration,
    /// and [`LoggerError::NotFoundDriver`] when its driver does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// let error = DriverFactory::get_channel_config("nothing").unwrap_err();
    ///
    /// assert!(matches!(error, LoggerError::NotImplementedConfig { .. }));
    /// ```
    pub fn get_channel_config(channel: &str) -> Result<Channel, LoggerError> {
        let state = crate::registry::state();
        let name = state.name_of(channel);
        let config = state.logging.channels.get(name).cloned().ok_or_else(|| {
            LoggerError::NotImplementedConfig {
                channel: name.to_string(),
            }
        })?;

        if maker(&config.driver).is_none() {
            return Err(LoggerError::NotFoundDriver {
                name: config.driver,
            });
        }

        Ok(config)
    }
}

/// A driver with the level of its channel, so it only receives the logs it writes.
pub(crate) struct Leveled {
    pub(crate) level: Level,
    pub(crate) driver: Arc<dyn Driver>,
}

impl Driver for Leveled {
    fn transport(&self, message: &Message) {
        if self.accepts(message.level()) {
            transport(self.driver.as_ref(), message);
        }
    }

    fn accepts(&self, level: Level) -> bool {
        level >= self.level
    }
}

/// The channels of a `stack`.
pub(crate) struct Stack {
    pub(crate) drivers: Vec<Arc<dyn Driver>>,
}

impl Driver for Stack {
    fn transport(&self, message: &Message) {
        for driver in &self.drivers {
            if driver.accepts(message.level()) {
                transport(driver.as_ref(), message);
            }
        }
    }

    fn accepts(&self, level: Level) -> bool {
        self.drivers.iter().any(|driver| driver.accepts(level))
    }
}

/// Run a driver. One that panics loses that log, and never the one who wrote it.
pub(crate) fn transport(driver: &dyn Driver, message: &Message) {
    let _ = catch_unwind(AssertUnwindSafe(|| driver.transport(message)));
}

/// Writes in the terminal.
struct Console {
    channel: Channel,
}

impl Driver for Console {
    fn transport(&self, message: &Message) {
        let mut line = self.channel.format(message, false);

        line.push('\n');

        // A closed terminal, as a pipe that ended, loses the log without stopping anything.
        let _ = match self.channel.stream_for(message.level()) {
            Stream::Stdout => std::io::stdout().lock().write_all(line.as_bytes()),
            Stream::Stderr => std::io::stderr().lock().write_all(line.as_bytes()),
        };
    }
}

/// Writes nothing.
struct Null;

impl Driver for Null {
    fn transport(&self, _: &Message) {}
}

/// Write a problem of the logger itself in `stderr`. It never has a value of the
/// configuration, as the URL of a webhook.
pub(crate) fn report(problem: &str) {
    let _ = writeln!(std::io::stderr().lock(), "athenna-logger: {problem}");
}
