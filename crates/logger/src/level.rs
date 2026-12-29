use std::fmt::{self, Display, Formatter};

use athenna_common::Color;
use serde::{Deserialize, Serialize};

/// How important a log is, from the least to the most.
///
/// A channel writes the logs of its level and above, so a channel of `Warn` writes `warn`,
/// `error` and `fatal`.
///
/// # Examples
///
/// ```
/// use athenna_logger::Level;
///
/// assert!(Level::Error > Level::Warn);
/// assert_eq!(Level::Success.to_string(), "success");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Each step of the code, to follow it.
    Trace,
    /// What helps to find a problem.
    Debug,
    /// What happened.
    Info,
    /// Something that went well.
    Success,
    /// Something that may be a problem.
    Warn,
    /// Something that failed.
    Error,
    /// Something that stops the application.
    Fatal,
}

impl Level {
    /// The name of the level, as `info`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Level;
    ///
    /// assert_eq!(Level::Fatal.as_str(), "fatal");
    /// ```
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Trace => "trace",
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Success => "success",
            Level::Warn => "warn",
            Level::Error => "error",
            Level::Fatal => "fatal",
        }
    }

    /// The level painted for the `cli` formatter, as `[  info  ]`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Color;
    /// use athenna_logger::Level;
    ///
    /// assert_eq!(Color::remove_colors(&Level::Info.cli()), "[  info  ]");
    /// ```
    pub fn cli(self) -> String {
        self.style()
            .bold()
            .paint(format!("[  {}  ]", self.as_str()))
    }

    /// The level painted for the `simple` formatter, as `[INFO]`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Color;
    /// use athenna_logger::Level;
    ///
    /// assert_eq!(Color::remove_colors(&Level::Warn.simple()), "[WARN]");
    /// ```
    pub fn simple(self) -> String {
        self.style()
            .bold()
            .paint(format!("[{}]", self.as_str().to_uppercase()))
    }

    /// The emoji of the level, for the `message` formatter.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Level;
    ///
    /// assert_eq!(Level::Success.emoji(), "\u{2705}");
    /// ```
    pub fn emoji(self) -> &'static str {
        match self {
            Level::Trace => "\u{1F43E}",
            Level::Debug => "\u{1F50E}",
            Level::Info => "\u{2139}",
            Level::Success => "\u{2705}",
            Level::Warn => "\u{26A0}",
            Level::Error => "\u{274C}",
            Level::Fatal => "\u{1F6D1}",
        }
    }

    /// Paint a text with the color of the level.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Color;
    /// use athenna_logger::Level;
    ///
    /// let painted = Level::Error.paint("it failed");
    ///
    /// assert_eq!(Color::remove_colors(&painted), "it failed");
    /// ```
    pub fn paint(self, text: impl Display) -> String {
        self.style().paint(text)
    }

    fn style(self) -> athenna_common::Style {
        match self {
            Level::Trace => Color::trace(),
            Level::Debug => Color::debug(),
            Level::Info => Color::info(),
            Level::Success => Color::success(),
            Level::Warn => Color::warn(),
            Level::Error => Color::error(),
            Level::Fatal => Color::fatal(),
        }
    }

    /// The level of an event of `tracing`, which has no `success` and no `fatal`.
    pub(crate) fn of_tracing(level: tracing::Level) -> Self {
        match level {
            tracing::Level::TRACE => Level::Trace,
            tracing::Level::DEBUG => Level::Debug,
            tracing::Level::INFO => Level::Info,
            tracing::Level::WARN => Level::Warn,
            _ => Level::Error,
        }
    }
}

impl Display for Level {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Where the `console` driver writes.
///
/// Without one, `error` and `fatal` go to `stderr` and the other levels to `stdout`.
///
/// # Examples
///
/// ```
/// use athenna_logger::{Channel, Level, Stream};
///
/// let channel = Channel::console().stream(Stream::Stderr);
///
/// assert_eq!(channel.stream_for(Level::Info), Stream::Stderr);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stream {
    /// The standard output.
    Stdout,
    /// The standard error.
    Stderr,
}
