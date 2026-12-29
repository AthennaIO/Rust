//! The fake of `self.logger` for the tests: what the commands write stays in memory.

use std::sync::{Mutex, MutexGuard, PoisonError};

use athenna_common::Color;
use athenna_logger::{Channel, Level, Stream};
use regex::Regex;
use serde::Serialize;

static LINES: Mutex<Option<Vec<(Stream, String)>>> = Mutex::new(None);

fn lines() -> MutexGuard<'static, Option<Vec<(Stream, String)>>> {
    LINES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keep the lines of a text, without colors, when the fake is on.
pub(crate) fn record(stream: Stream, text: &str) -> bool {
    let mut lines = lines();
    let Some(lines) = lines.as_mut() else {
        return false;
    };

    for line in Color::apply(text).split('\n') {
        lines.push((stream, Color::remove_colors(line)));
    }

    true
}

/// Keep a log of a level as the formatter `cli` writes it: `[  info  ] text`.
pub(crate) fn level(level: Level, message: &impl Serialize) -> bool {
    if !active() {
        return false;
    }

    let text = match serde_json::to_value(message) {
        Ok(serde_json::Value::String(text)) => text,
        Ok(other) => other.to_string(),
        Err(_) => String::new(),
    };
    let stream = Channel::console().stream_for(level);

    record(stream, &format!("{} {text}", level.cli()))
}

/// Whether the fake is on.
pub(crate) fn active() -> bool {
    lines().is_some()
}

/// What the commands wrote with `self.logger`, from `CommandLogger::fake()`, with asserts.
///
/// The colors are left out. `.stdout()` and `.stderr()` look at one stream only.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::CommandLogger;
///
/// let logger = CommandLogger::fake();
///
/// // A command writes `self.logger.success("Saved")`, and an error.
/// # athenna_artisan::Context::shared().logger.success("Saved");
/// # athenna_artisan::Context::shared().logger.error("Lost");
///
/// logger.assert_logged("Saved");
/// logger.stderr().assert_logged("[  error  ] Lost");
/// logger.stdout().assert_not_logged("Lost");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub struct LoggerFake {
    stream: Option<Stream>,
}

impl LoggerFake {
    pub(crate) fn start() -> Self {
        *lines() = Some(Vec::new());

        Self { stream: None }
    }

    /// Look at `stdout` only.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandLogger;
    ///
    /// let logger = CommandLogger::fake();
    ///
    /// # athenna_artisan::Context::shared().logger.info("Ready");
    /// logger.stdout().assert_logged("Ready");
    /// ```
    pub fn stdout(&self) -> Self {
        Self {
            stream: Some(Stream::Stdout),
        }
    }

    /// Look at `stderr` only.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandLogger;
    ///
    /// let logger = CommandLogger::fake();
    ///
    /// # athenna_artisan::Context::shared().logger.error("It failed");
    /// logger.stderr().assert_logged("It failed");
    /// ```
    pub fn stderr(&self) -> Self {
        Self {
            stream: Some(Stream::Stderr),
        }
    }

    /// What was written, one line for each line.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandLogger;
    ///
    /// let logger = CommandLogger::fake();
    ///
    /// # athenna_artisan::Context::shared().logger.simple("Hello");
    /// assert_eq!(logger.output(), "Hello");
    /// ```
    pub fn output(&self) -> String {
        lines()
            .as_ref()
            .map(|lines| {
                lines
                    .iter()
                    .filter(|(stream, _)| self.stream.is_none_or(|only| only == *stream))
                    .map(|(_, line)| line.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default()
    }

    /// Fail the test when nothing written has this text.
    ///
    /// # Panics
    ///
    /// When the text is not there.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandLogger;
    ///
    /// let logger = CommandLogger::fake();
    ///
    /// # athenna_artisan::Context::shared().logger.success("Saved 7 users");
    /// logger.assert_logged("Saved 7 users");
    /// ```
    #[track_caller]
    pub fn assert_logged(&self, text: &str) {
        let output = self.output();

        assert!(
            output.contains(text),
            "expected the logs to have {text:?}, but they are:\n{output}"
        );
    }

    /// Fail the test when something written has this text.
    ///
    /// # Panics
    ///
    /// When the text is there.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandLogger;
    ///
    /// let logger = CommandLogger::fake();
    ///
    /// logger.assert_not_logged("password");
    /// ```
    #[track_caller]
    pub fn assert_not_logged(&self, text: &str) {
        let output = self.output();

        assert!(
            !output.contains(text),
            "expected the logs not to have {text:?}, but they are:\n{output}"
        );
    }

    /// Fail the test when nothing written matches the regular expression.
    ///
    /// # Panics
    ///
    /// When nothing matches, or when the expression is not valid.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandLogger;
    ///
    /// let logger = CommandLogger::fake();
    ///
    /// # athenna_artisan::Context::shared().logger.simple("Seeded in 12ms");
    /// logger.assert_log_matches(r"Seeded in \d+ms");
    /// ```
    #[track_caller]
    pub fn assert_log_matches(&self, pattern: &str) {
        let output = self.output();

        assert!(
            matches(pattern, &output),
            "expected the logs to match {pattern:?}, but they are:\n{output}"
        );
    }

    /// Fail the test when something written matches the regular expression.
    ///
    /// # Panics
    ///
    /// When something matches, or when the expression is not valid.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandLogger;
    ///
    /// let logger = CommandLogger::fake();
    ///
    /// logger.assert_log_not_matches(r"\[  error  \]");
    /// ```
    #[track_caller]
    pub fn assert_log_not_matches(&self, pattern: &str) {
        let output = self.output();

        assert!(
            !matches(pattern, &output),
            "expected the logs not to match {pattern:?}, but they are:\n{output}"
        );
    }
}

#[track_caller]
pub(crate) fn matches(pattern: &str, output: &str) -> bool {
    let regex = Regex::new(pattern);

    assert!(
        regex.is_ok(),
        "the regular expression {pattern:?} is not valid"
    );

    regex.is_ok_and(|regex| regex.is_match(output))
}
