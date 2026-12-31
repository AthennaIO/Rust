//! Logs to the terminal, files and external services.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). [`Log`] writes in the
//! channels of `logging.channels`, each with a driver, as `console` or `file`, and a
//! formatter, as `json`.
//!
//! - The values of the fields of `logging.hidden`, as `password` and `token`, are written
//!   as `***`, at any depth and in the query of a URL.
//! - A log never waits: a file or a webhook receives it from a thread of its own.
//! - The fields of the spans of `tracing` around a log go in its `context`, and the events
//!   of the other crates, as `sqlx`, go to the default channel, filtered by `LOG_LEVEL`.
//!
//! ```
//! use athenna_logger::prelude::*;
//! use serde_json::json;
//!
//! Log::info("Order shipped");
//! Log::error(json!({ "msg": "The payment failed", "order": 7, "token": "hidden" }));
//!
//! let log = Log::create(json!({ "namespace": "Orders" }));
//!
//! log.success("Order shipped");
//! ```
//!
//! # Features
//!
//! | Feature | What it adds |
//! | --- | --- |
//! | `otel` | The driver `otel`, which sends the logs to OpenTelemetry |
//! | `slack` | The driver `slack`, for an incoming webhook of Slack |
//! | `discord` | The driver `discord`, for a webhook of Discord |
//! | `telegram` | The driver `telegram`, for a chat of Telegram, through a bot |

extern crate self as athenna_logger;

mod channel;
mod config;
mod driver;
mod error;
mod formatter;
mod hide;
mod layer;
mod level;
mod logger;
mod message;
mod otel;
mod provider;
mod registry;
#[cfg(feature = "webhook")]
mod webhook;
mod writer;

pub use channel::Channel;
pub use config::Logging;
pub use driver::{Driver, DriverFactory};
pub use error::LoggerError;
pub use formatter::{Formatter, FormatterConfig, FormatterFactory, RequestLog};
pub use layer::LogLayer;
pub use level::{Level, Stream};
pub use logger::{Log, Logger};
pub use message::Message;
#[cfg(feature = "otel")]
pub use otel::OtelDriver;
pub use provider::LoggerProvider;

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{
        Channel, Driver, DriverFactory, Formatter, FormatterConfig, FormatterFactory, Level, Log,
        Logger, LoggerError, Logging, Message, RequestLog, Stream,
    };
}

/// What other crates of Athenna use. Not part of the API.
#[doc(hidden)]
pub mod __private {
    use std::sync::atomic::{AtomicBool, Ordering};

    static PANICS_LOGGED: AtomicBool = AtomicBool::new(false);

    /// Tell that a hook already writes every panic as `fatal`, with its place in the code,
    /// as the one of `#[athenna::main]` of `core`.
    #[doc(hidden)]
    pub fn set_panics_logged() {
        PANICS_LOGGED.store(true, Ordering::SeqCst);
    }

    /// Whether a hook already writes every panic, so `http` does not write the error of a
    /// panic again.
    #[doc(hidden)]
    pub fn panics_logged() -> bool {
        PANICS_LOGGED.load(Ordering::SeqCst)
    }
}
