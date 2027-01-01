use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{Map, Value};

use crate::Level;
use crate::hide::Hider;

/// The keys of the JSON of a log that the fields of the log never replace.
pub(crate) const PROTECTED: [&str; 7] = [
    "level",
    "date",
    "timestamp",
    "pid",
    "hostname",
    "trace_id",
    "span_id",
];

/// One log, as the formatters and the drivers receive it.
///
/// The values of the fields of `logging.hidden` are already `***`, so a formatter or a
/// driver of the project never sees them.
///
/// # Examples
///
/// ```
/// use athenna_logger::{Level, Message};
/// use serde_json::json;
///
/// let message = Message::new(Level::Info, json!({ "msg": "Paid", "password": "p4ss" }));
///
/// assert_eq!(message.level(), Level::Info);
/// assert_eq!(message.text(), r#"{"msg":"Paid","password":"***"}"#);
/// ```
#[derive(Debug, Clone)]
pub struct Message {
    level: Level,
    value: Value,
    defaults: Option<Arc<Map<String, Value>>>,
    context: Map<String, Value>,
    location: Option<String>,
    target: Option<String>,
    time: SystemTime,
    trace: Option<(String, String)>,
}

impl Message {
    /// A log of a level, with the fields of `logging.hidden` hidden. `Log::info()` and the
    /// other methods create it, and a test of a formatter may create one too.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// let message = Message::new(Level::Warn, "The stock is low");
    ///
    /// assert_eq!(message.text(), "The stock is low");
    /// ```
    pub fn new(level: Level, value: impl Serialize) -> Self {
        let state = crate::registry::state();

        Self::build(level, value, None, None, &state.hider)
    }

    pub(crate) fn build(
        level: Level,
        value: impl Serialize,
        defaults: Option<Arc<Map<String, Value>>>,
        location: Option<String>,
        hider: &Hider,
    ) -> Self {
        let mut value = serde_json::to_value(value).unwrap_or_else(|error| {
            Value::String(format!("the log could not be written as JSON: {error}"))
        });

        hider.value(&mut value);

        // A text may paint its parts, as `Color::apply()` does: `({yellow,bold} text)`.
        if let Value::String(text) = &mut value
            && text.contains("({")
        {
            *text = athenna_common::Color::apply(text);
        }

        let mut context = crate::layer::current_context();

        hider.map(&mut context);

        Self {
            level,
            value,
            defaults,
            context,
            location,
            target: None,
            time: SystemTime::now(),
            trace: crate::otel::current_trace(),
        }
    }

    /// The log of an event of `tracing`, from another crate.
    pub(crate) fn of_event(
        level: Level,
        value: Map<String, Value>,
        target: &str,
        location: Option<String>,
        context: Map<String, Value>,
        hider: &Hider,
    ) -> Self {
        // An event with only a message is a text, as `Log::info("text")`.
        let mut value = match value.get("msg") {
            Some(Value::String(text)) if value.len() == 1 => Value::String(text.clone()),
            _ => Value::Object(value),
        };
        let mut context = context;

        hider.value(&mut value);
        hider.map(&mut context);

        Self {
            level,
            value,
            defaults: None,
            context,
            location,
            target: Some(target.to_string()),
            time: SystemTime::now(),
            trace: crate::otel::current_trace(),
        }
    }

    /// The level of the log.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert_eq!(Message::new(Level::Fatal, "Down").level(), Level::Fatal);
    /// ```
    pub fn level(&self) -> Level {
        self.level
    }

    /// What the log received, as JSON: a text, or the object of its fields.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    /// use serde_json::json;
    ///
    /// let message = Message::new(Level::Info, json!({ "id": 7 }));
    ///
    /// assert_eq!(message.value(), &json!({ "id": 7 }));
    /// ```
    pub fn value(&self) -> &Value {
        &self.value
    }

    /// The log as a text: a text stays as it is, and the rest is written as JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    /// use serde_json::json;
    ///
    /// assert_eq!(Message::new(Level::Info, "Paid").text(), "Paid");
    /// assert_eq!(Message::new(Level::Info, json!({ "id": 7 })).text(), r#"{"id":7}"#);
    /// ```
    pub fn text(&self) -> String {
        match &self.value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        }
    }

    /// The fields of `Log::create()`, which the JSON of each log of that logger has.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert!(Message::new(Level::Info, "Paid").defaults().is_none());
    /// ```
    pub fn defaults(&self) -> Option<&Map<String, Value>> {
        self.defaults.as_deref()
    }

    /// The fields of the spans of `tracing` around the log, from the outer to the inner
    /// one, such as the id of the request.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert!(Message::new(Level::Info, "Paid").context().is_empty());
    /// ```
    pub fn context(&self) -> &Map<String, Value> {
        &self.context
    }

    /// Where the log was written, as `src/orders.rs:42`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert!(Message::new(Level::Info, "Paid").location().is_none());
    /// ```
    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }

    /// The crate of an event of `tracing`, as `sqlx::query`. `None` for a log of `Log::`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert!(Message::new(Level::Info, "Paid").target().is_none());
    /// ```
    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    /// When the log was written.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::SystemTime;
    ///
    /// use athenna_logger::{Level, Message};
    ///
    /// assert!(Message::new(Level::Info, "Paid").time() <= SystemTime::now());
    /// ```
    pub fn time(&self) -> SystemTime {
        self.time
    }

    /// When the log was written, in ISO 8601 and in UTC, as `2026-12-24T13:05:07.120Z`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert!(Message::new(Level::Info, "Paid").date().ends_with('Z'));
    /// ```
    pub fn date(&self) -> String {
        athenna_common::__private::iso_text(self.time)
    }

    /// When the log was written, in UTC, as `2026-12-24 13:05:07`, for the `simple`
    /// formatter.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert_eq!(Message::new(Level::Info, "Paid").timestamp().len(), 19);
    /// ```
    pub fn timestamp(&self) -> String {
        let date = self.date();

        date.get(..19).unwrap_or(&date).replace('T', " ")
    }

    /// The milliseconds since 1970 when the log was written.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert!(Message::new(Level::Info, "Paid").millis() > 0);
    /// ```
    pub fn millis(&self) -> u64 {
        let since = self.time.duration_since(UNIX_EPOCH).unwrap_or_default();

        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    }

    /// The id of the process.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert_eq!(Message::new(Level::Info, "Paid").pid(), std::process::id());
    /// ```
    pub fn pid(&self) -> u32 {
        std::process::id()
    }

    /// The name of the machine.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert!(!Message::new(Level::Info, "Paid").hostname().is_empty());
    /// ```
    pub fn hostname(&self) -> &'static str {
        static HOSTNAME: OnceLock<String> = OnceLock::new();

        HOSTNAME.get_or_init(|| gethostname::gethostname().to_string_lossy().into_owned())
    }

    /// The id of the trace of OpenTelemetry around the log, with the feature `otel`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert!(Message::new(Level::Info, "Paid").trace_id().is_none());
    /// ```
    pub fn trace_id(&self) -> Option<&str> {
        self.trace.as_ref().map(|(trace, _)| trace.as_str())
    }

    /// The id of the span of OpenTelemetry around the log, with the feature `otel`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    ///
    /// assert!(Message::new(Level::Info, "Paid").span_id().is_none());
    /// ```
    pub fn span_id(&self) -> Option<&str> {
        self.trace.as_ref().map(|(_, span)| span.as_str())
    }

    /// The log as the `json` formatter writes it: the fields of `Log::create()`, then
    /// `level`, `msg`, `date`, `timestamp`, `pid`, `hostname`, `trace_id`, `span_id`,
    /// `target`, `location` and `context`, then the fields of the log. A field of the log
    /// never replaces `level`, `date`, `timestamp`, `pid`, `hostname`, `trace_id` or `span_id`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Level, Message};
    /// use serde_json::json;
    ///
    /// let json = Message::new(Level::Error, json!({ "msg": "Failed", "level": "info" })).to_json();
    ///
    /// assert_eq!(json["level"], "error");
    /// assert_eq!(json["msg"], "Failed");
    /// ```
    pub fn to_json(&self) -> Map<String, Value> {
        let mut json = self.base();

        if let Some(target) = &self.target {
            json.insert("target".into(), Value::String(target.clone()));
        }

        if let Some(location) = &self.location {
            json.insert("location".into(), Value::String(location.clone()));
        }

        if !self.context.is_empty() {
            json.insert("context".into(), Value::Object(self.context.clone()));
        }

        match &self.value {
            Value::Object(fields) => {
                for (key, value) in fields {
                    if !PROTECTED.contains(&key.as_str()) {
                        json.insert(key.clone(), value.clone());
                    }
                }
            }
            other => {
                json.insert("msg".into(), other.clone());
            }
        }

        if json.get("msg").is_some_and(Value::is_null) {
            json.remove("msg");
        }

        json
    }

    /// The fields that every JSON line starts with.
    pub(crate) fn base(&self) -> Map<String, Value> {
        let mut json = Map::new();

        if let Some(defaults) = &self.defaults {
            for (key, value) in defaults.iter() {
                json.insert(key.clone(), value.clone());
            }
        }

        json.insert("level".into(), Value::String(self.level.to_string()));
        json.insert("msg".into(), Value::Null);
        json.insert("date".into(), Value::String(self.date()));
        json.insert("timestamp".into(), Value::from(self.millis()));
        json.insert("pid".into(), Value::String(self.pid().to_string()));
        json.insert(
            "hostname".into(),
            Value::String(self.hostname().to_string()),
        );
        json.insert(
            "trace_id".into(),
            self.trace_id().map_or(Value::Null, Value::from),
        );
        json.insert(
            "span_id".into(),
            self.span_id().map_or(Value::Null, Value::from),
        );

        json
    }
}

/// A text of a log that goes in one line: a new line, a carriage return and the other
/// control characters are escaped, so a log cannot write a false line. The tab and the
/// escape of the colors stay.
pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(character) = rest.chars().next() {
        rest = &rest[character.len_utf8()..];

        match character {
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push(character),
            // Only a color, as `ESC[1;33m`, goes to the terminal: another sequence, as the
            // one that erases the line above, could hide a log.
            '\u{1b}' if color_length(rest) > 0 => {
                let length = color_length(rest);

                escaped.push(character);
                escaped.push_str(&rest[..length]);
                rest = &rest[length..];
            }
            other if other.is_control() => {
                escaped.push_str(&format!("\\u{{{:x}}}", u32::from(other)));
            }
            other => escaped.push(other),
        }
    }

    escaped
}

/// The length of `[1;33m` at the start of a text after an `ESC`, or 0 when it is not a
/// color.
fn color_length(text: &str) -> usize {
    let Some(parameters) = text.strip_prefix('[') else {
        return 0;
    };
    let digits = parameters
        .bytes()
        .take_while(|byte| byte.is_ascii_digit() || *byte == b';')
        .count();

    if parameters.as_bytes().get(digits) == Some(&b'm') {
        digits + 2
    } else {
        0
    }
}
