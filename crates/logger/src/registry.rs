//! The channels, built once for each configuration: a log only finds its driver. When
//! `logging` changes, as with `Config::set()` in a test, or a driver or a formatter is
//! added, the channels are built again.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use athenna_config::{Config, Section};
use tracing_subscriber::filter::{LevelFilter, Targets};

use crate::driver::{Leveled, Maker, Stack, maker, report};
use crate::hide::Hider;
use crate::{Channel, Driver, FormatterFactory, Level, LoggerError, Logging, Stream};

/// The most selections that are kept, so loggers of many different options do not grow
/// the memory forever.
const KEPT: usize = 256;

pub(crate) type Built = Result<Arc<dyn Driver>, LoggerError>;

pub(crate) struct State {
    pub(crate) logging: Section<Logging>,
    generation: u64,
    pub(crate) hider: Hider,
    pub(crate) filter: Targets,
    built: RwLock<HashMap<Arc<str>, Built>>,
    reported: Mutex<HashSet<Arc<str>>>,
}

static STATE: RwLock<Option<Arc<State>>> = RwLock::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// What a thread keeps of [`state()`], while the configuration, the drivers and the
/// formatters do not change.
struct Local {
    config: u64,
    generation: u64,
    state: Arc<State>,
    drivers: Drivers,
}

thread_local! {
    static LOCAL: RefCell<Option<Local>> = const { RefCell::new(None) };
}

/// The drivers that a thread already found, by the key of their logger.
#[derive(Default)]
pub(crate) struct Drivers(HashMap<Arc<str>, Built>);

impl Drivers {
    /// The driver of a logger, from this thread, or from the channels of `state`.
    pub(crate) fn get(
        &mut self,
        state: &State,
        key: &Arc<str>,
        resolve: impl FnOnce(&State) -> Built,
    ) -> Option<&Built> {
        if !self.0.contains_key(&**key) {
            if self.0.len() >= KEPT {
                self.0.clear();
            }

            self.0.insert(Arc::clone(key), state.driver(key, resolve));
        }

        self.0.get(&**key)
    }
}

/// Run `f`, once, with the state of now and the drivers of this thread.
///
/// Each thread keeps its own copy, so the hot path of a log, and of each event of
/// `tracing` that `LOG_LEVEL` filters, takes no lock and changes no shared counter: with
/// many threads, a shared one costs microseconds for each event.
pub(crate) fn with_state<R>(mut f: impl FnMut(&State, &mut Drivers) -> R) -> R {
    let config = athenna_config::__private::version();
    let generation = GENERATION.load(Ordering::Acquire);

    let done = LOCAL
        .try_with(|cell| {
            let mut slot = cell.try_borrow_mut().ok()?;
            let fresh = slot
                .as_ref()
                .is_some_and(|local| local.config == config && local.generation == generation);

            if !fresh {
                *slot = Some(Local {
                    config,
                    generation,
                    state: state(),
                    drivers: Drivers::default(),
                });
            }

            let local = slot.as_mut()?;

            Some(f(&local.state, &mut local.drivers))
        })
        .ok()
        .flatten();

    match done {
        Some(result) => result,
        // At the end of the thread, or in a log written while this thread writes another.
        None => f(&state(), &mut Drivers::default()),
    }
}

/// A driver or a formatter was added.
pub(crate) fn changed() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
}

/// The channels of the configuration of now.
pub(crate) fn state() -> Arc<State> {
    let logging = Config::get::<Logging>();
    let generation = GENERATION.load(Ordering::Acquire);

    {
        let current = STATE
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if let Some(state) = current.as_ref()
            && std::ptr::eq(&*state.logging, &*logging)
            && state.generation == generation
        {
            return Arc::clone(state);
        }
    }

    let state = Arc::new(State {
        hider: Hider::new(&logging.hidden),
        filter: filter(&logging.level).unwrap_or_else(|_| info()),
        logging,
        generation,
        built: RwLock::new(HashMap::new()),
        reported: Mutex::new(HashSet::new()),
    });

    *STATE
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::clone(&state));

    state
}

fn info() -> Targets {
    Targets::new().with_default(LevelFilter::INFO)
}

pub(crate) fn filter(level: &str) -> Result<Targets, LoggerError> {
    if level.trim().is_empty() {
        return Ok(info());
    }

    // `Targets` reads a word without `=` as the name of a crate, so `warning` would turn
    // every crate off. Here it has to be a level.
    for part in level.split(',').map(str::trim) {
        if !part.is_empty() && !part.contains('=') && part.parse::<LevelFilter>().is_err() {
            return Err(LoggerError::InvalidFilter {
                reason: format!("`{part}` is not a level"),
            });
        }
    }

    level
        .parse::<Targets>()
        .map_err(|error| LoggerError::InvalidFilter {
            reason: error.to_string(),
        })
}

impl State {
    /// The name of a channel, with `default` as the one of `logging.default`.
    pub(crate) fn name_of<'a>(&'a self, name: &'a str) -> &'a str {
        if name == "default" {
            &self.logging.default
        } else {
            name
        }
    }

    /// The driver of a selection of a logger, built on its first log.
    pub(crate) fn driver(&self, key: &Arc<str>, resolve: impl FnOnce(&State) -> Built) -> Built {
        if let Some(built) = self
            .built
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(key)
        {
            return built.clone();
        }

        let built = resolve(self);
        let mut kept = self
            .built
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if kept.len() >= KEPT {
            kept.clear();
        }

        kept.insert(Arc::clone(key), built.clone());

        built
    }

    /// The driver of a channel by its name, with the options of the logger in place of its
    /// own. Without the channel in the configuration, `or_vanilla` uses the built-in one.
    pub(crate) fn resolve(&self, name: &str, or_vanilla: bool, options: Option<&Channel>) -> Built {
        let name = self.name_of(name);
        let channel = match self.logging.channels.get(name) {
            Some(channel) => channel.clone(),
            None if or_vanilla => vanilla(name).unwrap_or_else(Channel::console),
            None => {
                return Err(LoggerError::NotImplementedConfig {
                    channel: name.to_string(),
                });
            }
        };
        let channel = match options {
            Some(options) => channel.under(options),
            None => channel,
        };

        build(self, &channel, &mut vec![name.to_string()])
    }

    /// Write a problem of a selection once, and not on each log.
    pub(crate) fn report_once(&self, key: &Arc<str>, error: &LoggerError) {
        let first = self
            .reported
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(Arc::clone(key));

        if first {
            report(&format!("the logs of a logger are not written: {error}"));
        }
    }
}

/// Build the driver of a channel. `visiting` has the stacks around it, to find a stack
/// that has itself.
pub(crate) fn build(state: &State, channel: &Channel, visiting: &mut Vec<String>) -> Built {
    if !FormatterFactory::has(channel.formatter_name()) {
        return Err(LoggerError::NotFoundFormatter {
            name: channel.formatter_name().to_string(),
        });
    }

    let Some(maker) = maker(&channel.driver) else {
        return Err(LoggerError::NotFoundDriver {
            name: channel.driver.clone(),
        });
    };

    match maker {
        Maker::Stack => {
            let mut drivers = Vec::with_capacity(channel.channels.len());

            for name in &channel.channels {
                if visiting.contains(name) {
                    return Err(LoggerError::StackLoop {
                        channel: name.clone(),
                    });
                }

                let inner = match state.logging.channels.get(name) {
                    Some(inner) => inner.clone(),
                    None => vanilla(name).ok_or_else(|| LoggerError::NotImplementedConfig {
                        channel: name.clone(),
                    })?,
                };

                visiting.push(name.clone());
                drivers.push(build(state, &inner.under(channel), visiting)?);
                visiting.pop();
            }

            Ok(Arc::new(Stack { drivers }))
        }
        Maker::Build(make) => {
            if let Some(option) = missing_option(channel) {
                return Err(LoggerError::MissingOption {
                    driver: channel.driver.clone(),
                    option,
                });
            }

            Ok(Arc::new(Leveled {
                level: channel.min_level(),
                driver: make(channel.clone()),
            }))
        }
    }
}

/// The options that a driver of the framework needs.
fn missing_option(channel: &Channel) -> Option<&'static str> {
    match channel.driver.as_str() {
        "slack" | "discord" if channel.url.is_none() => Some("url"),
        "telegram" if channel.token.is_none() => Some("token"),
        "telegram" if channel.chat_id.is_none() => Some("chat_id"),
        _ => None,
    }
}

/// The built-in channels, for a name that is not in the configuration. All of them but
/// `file` and `discard` write to the terminal.
pub(crate) fn vanilla(name: &str) -> Option<Channel> {
    let channel = match name {
        "default" | "stack" => Channel::stack(["application"]),
        "discard" => Channel::null(),
        "file" => Channel::new("file").level(Level::Trace).formatter("simple"),
        "console" => Channel::console().level(Level::Trace).formatter("cli"),
        "request" => Channel::console().level(Level::Trace).formatter("request"),
        "cronjob" | "queue" | "worker" => Channel::console().level(Level::Trace).formatter("json"),
        "exception" => Channel::console()
            .level(Level::Trace)
            .formatter("none")
            .stream(Stream::Stderr),
        "application" => Channel::console().level(Level::Trace).formatter("simple"),
        _ => return None,
    };

    Some(channel)
}

/// Build every channel of the configuration and the default one, as the boot does.
pub(crate) fn check() -> Result<(), LoggerError> {
    let state = state();

    filter(&state.logging.level)?;

    for (name, channel) in &state.logging.channels {
        build(&state, channel, &mut vec![name.clone()])?;
    }

    state.resolve("default", true, None).map(|_| ())
}
