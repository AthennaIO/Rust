//! A driver that keeps each line in memory, for the tests.

#![allow(dead_code)]

use std::sync::Mutex;

use athenna_logger::prelude::*;
use serde_json::Value;

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static MESSAGES: Mutex<Vec<Message>> = Mutex::new(Vec::new());

struct Memory {
    channel: Channel,
}

impl Driver for Memory {
    fn transport(&self, message: &Message) {
        let line = self.channel.format(message, true);

        LINES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(line);
        MESSAGES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(message.clone());
    }
}

/// Add the driver `memory`, once.
pub fn install() {
    let _ = DriverFactory::create_driver("memory", |channel| Memory { channel });
}

/// A channel of the driver `memory`, of every level, with a formatter.
pub fn memory(formatter: &str) -> Channel {
    install();

    Channel::new("memory")
        .level(Level::Trace)
        .formatter(formatter)
}

/// A logger that writes in memory with a formatter.
#[allow(clippy::unwrap_used)]
pub fn logger(formatter: &str) -> Logger {
    Log::vanilla(memory(formatter)).unwrap()
}

/// The lines written until now, and forget them.
pub fn lines() -> Vec<String> {
    std::mem::take(
        &mut *LINES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
}

/// The one line written until now.
pub fn line() -> String {
    let lines = lines();

    assert_eq!(lines.len(), 1, "{lines:?}");

    lines.into_iter().next().unwrap_or_default()
}

/// The one line written until now, as JSON.
pub fn json() -> Value {
    serde_json::from_str(&line()).unwrap_or(Value::Null)
}

/// The messages written until now, and forget them.
pub fn messages() -> Vec<Message> {
    std::mem::take(
        &mut *MESSAGES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
}
