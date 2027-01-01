use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, LazyLock, RwLock};

use athenna_common::Color;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::message::escape;
use crate::{LoggerError, Message};

/// Writes a log as a line of text: what the channel writes in the terminal, in a file, or
/// sends to a webhook.
///
/// A formatter of the project is registered with [`FormatterFactory::create_formatter()`],
/// and a channel uses it by its name.
///
/// # Examples
///
/// ```
/// use athenna_logger::prelude::*;
///
/// struct Short;
///
/// impl Formatter for Short {
///     fn format(&self, message: &Message, config: &FormatterConfig) -> String {
///         config.clean(format!("{}: {}", message.level(), message.text()))
///     }
/// }
///
/// FormatterFactory::create_formatter("short", Short).unwrap();
///
/// let channel = Channel::console().formatter("short");
///
/// assert_eq!(channel.format(&Message::new(Level::Info, "Paid"), true), "info: Paid");
/// ```
pub trait Formatter: Send + Sync + 'static {
    /// Write the log as one line, without the new line at the end.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// let cli = FormatterFactory::fabricate("cli").unwrap();
    /// let line = cli.format(&Message::new(Level::Warn, "Low stock"), &FormatterConfig::default());
    ///
    /// assert!(line.ends_with("Low stock"));
    /// ```
    fn format(&self, message: &Message, config: &FormatterConfig) -> String;
}

/// The options of the channel that a formatter receives.
///
/// # Examples
///
/// ```
/// use athenna_logger::prelude::*;
///
/// struct Upper;
///
/// impl Formatter for Upper {
///     fn format(&self, message: &Message, config: &FormatterConfig) -> String {
///         config.clean(message.level().paint(message.text().to_uppercase()))
///     }
/// }
/// # FormatterFactory::create_formatter("upper", Upper).unwrap();
/// # assert_eq!(Channel::console().formatter("upper").format(&Message::new(Level::Info, "ok"), true), "OK");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct FormatterConfig {
    /// Remove the colors, as for a file or a webhook.
    pub clean: bool,
    /// For `request`: one JSON line.
    pub as_json: bool,
    /// For `none`: the message as it is.
    pub without_parsers: bool,
    /// For `message`: the emoji in place of the one of the level.
    pub custom_emoji: Option<String>,
}

impl FormatterConfig {
    /// Remove the colors of a text when the channel asks for it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Color;
    /// use athenna_logger::prelude::*;
    ///
    /// struct Red;
    ///
    /// impl Formatter for Red {
    ///     fn format(&self, message: &Message, config: &FormatterConfig) -> String {
    ///         config.clean(Color::red().paint(message.text()))
    ///     }
    /// }
    /// # FormatterFactory::create_formatter("red", Red).unwrap();
    /// # assert_eq!(Channel::console().formatter("red").format(&Message::new(Level::Info, "ok"), true), "ok");
    /// ```
    pub fn clean(&self, text: String) -> String {
        if self.clean {
            Color::remove_colors(&text)
        } else {
            text
        }
    }
}

/// What a request formatter writes: a request and its response. The package `http` fills
/// it for each request.
///
/// # Examples
///
/// ```
/// use athenna_logger::prelude::*;
///
/// let request = RequestLog {
///     method: "POST".into(),
///     path: "/orders".into(),
///     status: 201,
///     duration: 12.4,
///     ..RequestLog::default()
/// };
///
/// let channel = Channel::console().formatter("request");
/// let line = channel.format(&Message::new(Level::Info, &request), true);
///
/// assert!(line.starts_with(" POST  201  /orders - "));
/// assert!(line.ends_with(" - 12ms"));
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RequestLog {
    /// The method, as `POST`.
    pub method: String,
    /// The whole URL, as `https://example.com/orders?page=2`.
    pub url: String,
    /// The path, as `/orders`.
    pub path: String,
    /// The status of the response.
    pub status: u16,
    /// How long the request took, in milliseconds.
    pub duration: f64,
    /// The parameters of the route.
    pub params: Value,
    /// The query.
    pub queries: Value,
    /// The headers of the request.
    pub headers: Value,
    /// The body of the request.
    pub body: Value,
    /// The headers of the response.
    pub response_headers: Value,
    /// The body of the response.
    pub response_body: Value,
    /// What the application added to the log.
    pub data: Value,
}

type Formatters = BTreeMap<String, Arc<dyn Formatter>>;

static FORMATTERS: LazyLock<RwLock<Formatters>> = LazyLock::new(|| {
    let mut formatters: Formatters = BTreeMap::new();

    formatters.insert("cli".into(), Arc::new(Cli));
    formatters.insert("json".into(), Arc::new(Json));
    formatters.insert("message".into(), Arc::new(MessageFormatter));
    formatters.insert("none".into(), Arc::new(NoneFormatter));
    formatters.insert("request".into(), Arc::new(Request));
    formatters.insert("simple".into(), Arc::new(Simple));

    RwLock::new(formatters)
});

fn formatters() -> std::sync::RwLockReadGuard<'static, Formatters> {
    FORMATTERS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The formatters that a channel may use.
///
/// # Examples
///
/// ```
/// use athenna_logger::FormatterFactory;
///
/// assert!(FormatterFactory::available_formatters().contains(&"json".to_string()));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct FormatterFactory;

impl FormatterFactory {
    /// The names of the formatters.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::FormatterFactory;
    ///
    /// let names = FormatterFactory::available_formatters();
    ///
    /// assert!(names.contains(&"json".to_string()) && names.contains(&"simple".to_string()));
    /// ```
    pub fn available_formatters() -> Vec<String> {
        formatters().keys().cloned().collect()
    }

    /// The formatter of a name.
    ///
    /// # Errors
    ///
    /// [`LoggerError::NotFoundFormatter`] when there is no formatter with that name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// let json = FormatterFactory::fabricate("json").unwrap();
    /// let line = json.format(&Message::new(Level::Info, "Paid"), &FormatterConfig::default());
    ///
    /// assert!(line.starts_with(r#"{"level":"info","msg":"Paid""#));
    /// ```
    pub fn fabricate(name: &str) -> Result<Arc<dyn Formatter>, LoggerError> {
        formatters()
            .get(name)
            .cloned()
            .ok_or_else(|| LoggerError::NotFoundFormatter { name: name.into() })
    }

    /// Add a formatter, which the channels use by its name.
    ///
    /// # Errors
    ///
    /// [`LoggerError::FormatterExist`] when a formatter already has that name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::prelude::*;
    ///
    /// struct Plain;
    ///
    /// impl Formatter for Plain {
    ///     fn format(&self, message: &Message, _: &FormatterConfig) -> String {
    ///         message.text()
    ///     }
    /// }
    ///
    /// FormatterFactory::create_formatter("plain", Plain).unwrap();
    ///
    /// assert!(FormatterFactory::create_formatter("plain", Plain).is_err());
    /// ```
    pub fn create_formatter(name: &str, formatter: impl Formatter) -> Result<(), LoggerError> {
        let mut formatters = FORMATTERS
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if formatters.contains_key(name) {
            return Err(LoggerError::FormatterExist { name: name.into() });
        }

        formatters.insert(name.into(), Arc::new(formatter));
        drop(formatters);
        crate::registry::changed();

        Ok(())
    }

    pub(crate) fn has(name: &str) -> bool {
        formatters().contains_key(name)
    }
}

/// Write a log with a formatter. One that does not exist, or that panics, writes the log
/// with `none`, and says why.
pub(crate) fn format_with(name: &str, message: &Message, config: &FormatterConfig) -> String {
    let Some(formatter) = formatters().get(name).cloned() else {
        return format!(
            "{} (the formatter `{name}` does not exist)",
            NoneFormatter.format(message, config)
        );
    };

    match catch_unwind(AssertUnwindSafe(|| formatter.format(message, config))) {
        Ok(line) => line,
        Err(_) => format!(
            "{} (the formatter `{name}` panicked)",
            NoneFormatter.format(message, config)
        ),
    }
}

/// `[  info  ] Order shipped`.
struct Cli;

impl Formatter for Cli {
    fn format(&self, message: &Message, config: &FormatterConfig) -> String {
        config.clean(format!(
            "{} {}",
            message.level().cli(),
            escape(&message.text())
        ))
    }
}

/// One JSON line, with `Message::to_json()`.
struct Json;

impl Formatter for Json {
    fn format(&self, message: &Message, config: &FormatterConfig) -> String {
        let mut json = message.to_json();

        // A file or a webhook does not want the colors of `({red} text)` in the JSON.
        if config.clean
            && let Some(Value::String(text)) = json.get_mut("msg")
        {
            *text = Color::remove_colors(text);
        }

        Value::Object(json).to_string()
    }
}

/// `ℹ - (4120) - (web-1): Order shipped`.
struct MessageFormatter;

impl Formatter for MessageFormatter {
    fn format(&self, message: &Message, config: &FormatterConfig) -> String {
        let emoji = config
            .custom_emoji
            .as_deref()
            .unwrap_or(message.level().emoji());

        config.clean(format!(
            "{emoji} - ({}) - ({}): {}",
            message.pid(),
            message.hostname(),
            escape(&message.text())
        ))
    }
}

/// The text of the log, as it is with `without_parsers`.
struct NoneFormatter;

impl Formatter for NoneFormatter {
    fn format(&self, message: &Message, config: &FormatterConfig) -> String {
        if config.without_parsers {
            return message.text();
        }

        config.clean(escape(&message.text()))
    }
}

/// ` POST  201  /orders - 2026-12-24T13:05:07.120Z - 12ms`, or one JSON line with
/// `as_json`.
struct Request;

impl Formatter for Request {
    fn format(&self, message: &Message, config: &FormatterConfig) -> String {
        let request = match message.value() {
            Value::Object(_) => serde_json::from_value::<RequestLog>(message.value().clone()),
            _ => return NoneFormatter.format(message, config),
        };
        let Ok(request) = request else {
            return NoneFormatter.format(message, config);
        };
        let duration = format!("{}ms", request.duration.round());

        if !config.as_json {
            return config.clean(format!(
                "{}{} {} - {} - {duration}",
                Color::http_method(&request.method),
                Color::status_code(request.status),
                escape(&request.path),
                message.date()
            ));
        }

        let mut json: Map<String, Value> = message.base();

        json.shift_remove("msg");

        if let Some(location) = message.location() {
            json.insert("location".into(), Value::String(location.into()));
        }

        if !message.context().is_empty() {
            json.insert("context".into(), Value::Object(message.context().clone()));
        }

        json.insert(
            "request".into(),
            json!({
                "url": request.url,
                "method": request.method,
                "body": request.body,
                "params": request.params,
                "queries": request.queries,
                "headers": request.headers,
            }),
        );
        json.insert(
            "response".into(),
            json!({ "body": request.response_body, "headers": request.response_headers }),
        );
        json.insert(
            "metadata".into(),
            json!({
                "method": request.method,
                "duration": duration,
                "status": if request.status <= 399 { "SUCCESS" } else { "ERROR" },
                "status_code": request.status,
                "url": request.url,
                "path": request.path,
                "data": request.data,
            }),
        );

        Value::Object(json).to_string()
    }
}

/// `[INFO] - 2026-12-24 13:05:07 - (4120) Order shipped`, with the color of the level.
struct Simple;

impl Formatter for Simple {
    fn format(&self, message: &Message, config: &FormatterConfig) -> String {
        config.clean(format!(
            "{} - {} - ({}) {}",
            message.level().simple(),
            message.timestamp(),
            message.pid(),
            message.level().paint(escape(&message.text()))
        ))
    }
}
