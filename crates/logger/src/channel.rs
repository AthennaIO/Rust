use std::collections::BTreeMap;

use athenna_common::Secret;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::formatter::FormatterConfig;
use crate::{Level, Message, Stream};

/// Where a log goes and how it is written: the options of one channel of `logging.channels`.
///
/// Start it with its driver, as `Channel::console()`, and add the options. An option that a
/// channel does not set takes its default: the level `info`, and the formatter `none`.
///
/// # Examples
///
/// ```
/// use athenna_logger::{Channel, Level};
///
/// let channel = Channel::console().level(Level::Trace).formatter("json");
///
/// assert!(channel.could_be_transported(Level::Debug));
/// assert_eq!(channel.formatter_name(), "json");
/// ```
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Channel {
    /// The driver, as `console`.
    pub driver: String,
    /// The lowest level that the channel writes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    /// The name of the formatter, as `json`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formatter: Option<String>,
    /// Where the `console` driver writes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<Stream>,
    /// For the formatter `request`: one JSON line instead of a short text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub as_json: Option<bool>,
    /// Remove the colors.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clean: Option<bool>,
    /// For the formatter `none`: write the message as it is, without the colors and the
    /// escapes of the other formatters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub without_parsers: Option<bool>,
    /// For the formatter `message`: the emoji in place of the one of the level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_emoji: Option<String>,
    /// For the driver `stack`: the channels that receive each log.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<String>,
    /// For the driver `file`: the path of the file, `Path::logs("athenna.log")` when it
    /// has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    /// For the drivers `slack` and `discord`: the URL of the webhook, which is a secret.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<Secret<String>>,
    /// For the driver `discord`: the name that writes the message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// For the driver `telegram`: the token of the bot, which is a secret.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<Secret<String>>,
    /// For the driver `telegram`: the chat that receives the messages.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    /// For the driver `telegram`: `HTML`, `Markdown` or `MarkdownV2`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parse_mode: Option<String>,
    /// The options of a driver of the project, read with [`Channel::option()`].
    #[serde(flatten)]
    pub options: BTreeMap<String, Value>,
}

impl Channel {
    /// A channel of a driver, such as one that the project created with
    /// `DriverFactory::create_driver()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::new("papertrail").option("host", "logs.example.com");
    ///
    /// assert_eq!(channel.driver, "papertrail");
    /// ```
    pub fn new(driver: impl Into<String>) -> Self {
        Self {
            driver: driver.into(),
            ..Self::default()
        }
    }

    /// A channel that writes in the terminal: `stdout`, or `stderr` for `error` and `fatal`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// assert_eq!(Channel::console().driver, "console");
    /// ```
    pub fn console() -> Self {
        Self::new("console")
    }

    /// A channel that adds each log at the end of a file, and creates the file and its
    /// folders when they do not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::file("storage/logs/athenna.log");
    ///
    /// assert_eq!(channel.file_path.as_deref(), Some("storage/logs/athenna.log"));
    /// ```
    pub fn file(path: impl Into<String>) -> Self {
        Self {
            file_path: Some(path.into()),
            ..Self::new("file")
        }
    }

    /// A channel that sends each log to other channels.
    ///
    /// The options of the stack, such as its formatter, replace the ones of its channels.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::stack(["console", "file"]);
    ///
    /// assert_eq!(channel.channels, ["console", "file"]);
    /// ```
    pub fn stack<Name: Into<String>>(channels: impl IntoIterator<Item = Name>) -> Self {
        Self {
            channels: channels.into_iter().map(Into::into).collect(),
            ..Self::new("stack")
        }
    }

    /// A channel that writes nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// assert_eq!(Channel::null().driver, "null");
    /// ```
    pub fn null() -> Self {
        Self::new("null")
    }

    /// A channel that sends each log to OpenTelemetry. The driver comes with the package
    /// `otel`, which also sends the logs to the collector, such as Loki.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// assert_eq!(Channel::otel().driver, "otel");
    /// ```
    pub fn otel() -> Self {
        Self::new("otel")
    }

    /// A channel that posts each log to an incoming webhook of Slack. It needs the feature
    /// `slack`. The URL is a `String`, so `env("SLACK_URL", "")` reads it from the `.env`
    /// file. An empty URL is no URL: the channel fails with
    /// [`LoggerError::MissingOption`](crate::LoggerError::MissingOption) when it is used.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_config::env;
    /// use athenna_logger::{Channel, Level};
    ///
    /// let channel = Channel::slack(env("SLACK_URL", "")).level(Level::Error);
    /// let fixed = Channel::slack("https://hooks.slack.com/services/T0/B0/x".into());
    ///
    /// assert_eq!(channel.driver, "slack");
    /// assert!(fixed.url.is_some());
    /// ```
    pub fn slack(url: String) -> Self {
        Self {
            url: filled(url).map(Secret::new),
            ..Self::new("slack")
        }
    }

    /// A channel that posts each log to a webhook of Discord. It needs the feature
    /// `discord`. As in [`Channel::slack`], the URL is a `String` and an empty one is no URL.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_config::env;
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::discord(env("DISCORD_URL", "")).username("Athenna");
    ///
    /// assert_eq!(channel.username.as_deref(), Some("Athenna"));
    /// ```
    pub fn discord(url: String) -> Self {
        Self {
            url: filled(url).map(Secret::new),
            ..Self::new("discord")
        }
    }

    /// A channel that sends each log to a chat of Telegram, through a bot. It needs the
    /// feature `telegram`. As in [`Channel::slack`], the token and the chat are `String`s,
    /// and an empty one is no option.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_config::env;
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::telegram(env("TELEGRAM_TOKEN", ""), "-100200".into()).parse_mode("HTML");
    ///
    /// assert_eq!(channel.chat_id.as_deref(), Some("-100200"));
    /// ```
    pub fn telegram(token: String, chat_id: String) -> Self {
        Self {
            token: filled(token).map(Secret::new),
            chat_id: filled(chat_id),
            ..Self::new("telegram")
        }
    }

    /// Choose the lowest level that the channel writes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Channel, Level};
    ///
    /// let channel = Channel::console().level(Level::Warn);
    ///
    /// assert!(!channel.could_be_transported(Level::Info));
    /// ```
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }

    /// Choose the formatter, as `json`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// assert_eq!(Channel::console().formatter("cli").formatter_name(), "cli");
    /// ```
    pub fn formatter(mut self, name: impl Into<String>) -> Self {
        self.formatter = Some(name.into());
        self
    }

    /// Choose where the `console` driver writes every level.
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
    pub fn stream(mut self, stream: Stream) -> Self {
        self.stream = Some(stream);
        self
    }

    /// Make the formatter `request` write one JSON line, with the request and the response.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::console().formatter("request").as_json();
    ///
    /// assert_eq!(channel.as_json, Some(true));
    /// ```
    pub fn as_json(mut self) -> Self {
        self.as_json = Some(true);
        self
    }

    /// Remove the colors from what the formatter writes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// assert_eq!(Channel::console().clean().clean, Some(true));
    /// ```
    pub fn clean(mut self) -> Self {
        self.clean = Some(true);
        self
    }

    /// Make the formatter `none` write the message as it is.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::console().without_parsers();
    ///
    /// assert_eq!(channel.without_parsers, Some(true));
    /// ```
    pub fn without_parsers(mut self) -> Self {
        self.without_parsers = Some(true);
        self
    }

    /// Choose the emoji of the formatter `message`, in place of the one of the level.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::console().formatter("message").custom_emoji("\u{1F680}");
    ///
    /// assert_eq!(channel.custom_emoji.as_deref(), Some("\u{1F680}"));
    /// ```
    pub fn custom_emoji(mut self, emoji: impl Into<String>) -> Self {
        self.custom_emoji = Some(emoji.into());
        self
    }

    /// Choose the name that writes the messages of the `discord` driver.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::discord("https://discord.com/api/webhooks/1/x".into()).username("Athenna");
    ///
    /// assert_eq!(channel.username.as_deref(), Some("Athenna"));
    /// ```
    pub fn username(mut self, username: impl Into<String>) -> Self {
        self.username = Some(username.into());
        self
    }

    /// Choose how Telegram reads the text: `HTML`, `Markdown` or `MarkdownV2`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::telegram("123:token".into(), "1".into()).parse_mode("MarkdownV2");
    ///
    /// assert_eq!(channel.parse_mode.as_deref(), Some("MarkdownV2"));
    /// ```
    pub fn parse_mode(mut self, mode: impl Into<String>) -> Self {
        self.parse_mode = Some(mode.into());
        self
    }

    /// Add an option for a driver of the project.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::new("papertrail").option("port", 514);
    ///
    /// assert_eq!(channel.read_option::<u16>("port"), Some(514));
    /// ```
    pub fn option(mut self, name: impl Into<String>, value: impl Serialize) -> Self {
        self.options.insert(
            name.into(),
            serde_json::to_value(value).unwrap_or(Value::Null),
        );
        self
    }

    /// Read an option of [`Channel::option()`], with its type. `None` when it does not exist
    /// or has another type.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// let channel = Channel::new("papertrail").option("host", "logs.example.com");
    ///
    /// assert_eq!(channel.read_option::<String>("host").as_deref(), Some("logs.example.com"));
    /// assert_eq!(channel.read_option::<u16>("host"), None);
    /// ```
    pub fn read_option<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        self.options
            .get(name)
            .and_then(|value| serde_json::from_value(value.clone()).ok())
    }

    /// The lowest level that the channel writes: `info` when it chose none.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Channel, Level};
    ///
    /// assert_eq!(Channel::console().min_level(), Level::Info);
    /// ```
    pub fn min_level(&self) -> Level {
        self.level.unwrap_or(Level::Info)
    }

    /// The name of the formatter: `none` when it chose none.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::Channel;
    ///
    /// assert_eq!(Channel::console().formatter_name(), "none");
    /// ```
    pub fn formatter_name(&self) -> &str {
        self.formatter.as_deref().unwrap_or("none")
    }

    /// Whether the channel writes a log of this level.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Channel, Level};
    ///
    /// let channel = Channel::console().level(Level::Warn);
    ///
    /// assert!(channel.could_be_transported(Level::Error));
    /// assert!(!channel.could_be_transported(Level::Info));
    /// ```
    pub fn could_be_transported(&self, level: Level) -> bool {
        level >= self.min_level()
    }

    /// Where a log of this level goes: the stream of the channel, or `stderr` for `error`
    /// and `fatal` and `stdout` for the others.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Channel, Level, Stream};
    ///
    /// assert_eq!(Channel::console().stream_for(Level::Fatal), Stream::Stderr);
    /// assert_eq!(Channel::console().stream_for(Level::Info), Stream::Stdout);
    /// ```
    pub fn stream_for(&self, level: Level) -> Stream {
        match (self.stream, level) {
            (Some(stream), _) => stream,
            (None, Level::Error | Level::Fatal) => Stream::Stderr,
            (None, _) => Stream::Stdout,
        }
    }

    /// Write a log with the formatter of the channel.
    /// `clean` removes the colors, as a file or a webhook needs.
    ///
    /// A formatter that does not exist, or that panics, writes the message as it is, with
    /// the reason.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::{Channel, Level, Message};
    ///
    /// let channel = Channel::console().formatter("cli");
    /// let message = Message::new(Level::Info, "Order shipped");
    ///
    /// assert_eq!(channel.format(&message, true), "[  info  ] Order shipped");
    /// ```
    pub fn format(&self, message: &Message, clean: bool) -> String {
        crate::formatter::format_with(
            self.formatter_name(),
            message,
            &self.formatter_config(clean),
        )
    }

    /// The options of the formatter, as the formatter receives them.
    pub(crate) fn formatter_config(&self, clean: bool) -> FormatterConfig {
        FormatterConfig {
            clean: clean || self.clean.unwrap_or(false),
            as_json: self.as_json.unwrap_or(false),
            without_parsers: self.without_parsers.unwrap_or(false),
            custom_emoji: self.custom_emoji.clone(),
        }
    }

    /// The channel of a stack, with the options that the stack chose in place of its own.
    pub(crate) fn under(&self, stack: &Channel) -> Channel {
        let mut channel = self.clone();

        macro_rules! take {
            ($($field:ident),*) => {
                $(if stack.$field.is_some() {
                    channel.$field = stack.$field.clone();
                })*
            };
        }

        take!(
            level,
            formatter,
            stream,
            as_json,
            clean,
            without_parsers,
            custom_emoji,
            file_path,
            url,
            username,
            token,
            chat_id,
            parse_mode
        );

        for (name, value) in &stack.options {
            channel.options.insert(name.clone(), value.clone());
        }

        channel
    }
}

/// The text, when it is not empty: an empty option, as a variable missing from `.env`,
/// is no option.
fn filled(text: String) -> Option<String> {
    match text.is_empty() {
        true => None,
        false => Some(text),
    }
}
