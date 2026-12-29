//! The driver `otel`, with the feature `otel`: each log goes to the logs of OpenTelemetry.
//! OpenTelemetry for Rust has no global provider of logs, so the package `otel`, which
//! creates the provider and its exporter, gives it with [`OtelDriver::set_provider()`].
//! Before that, the channel writes nothing.

/// The ids of the trace and of the span of OpenTelemetry around the log.
#[cfg(not(feature = "otel"))]
pub(crate) fn current_trace() -> Option<(String, String)> {
    None
}

#[cfg(feature = "otel")]
pub use enabled::OtelDriver;
#[cfg(feature = "otel")]
pub(crate) use enabled::{Otel, current_trace};

#[cfg(feature = "otel")]
mod enabled {
    use std::collections::HashMap;
    use std::sync::RwLock;

    use opentelemetry::logs::{AnyValue, LogRecord, Logger, LoggerProvider, Severity};
    use opentelemetry::trace::TraceContextExt;
    use opentelemetry::{Context, Key};
    use serde_json::Value;

    use crate::{Channel, Driver, Level, Message, Stream};

    type Emit = Box<dyn Fn(&Message, AnyValue, Stream) + Send + Sync>;

    static EMIT: RwLock<Option<Emit>> = RwLock::new(None);

    pub(crate) fn current_trace() -> Option<(String, String)> {
        let context = Context::current();
        let span = context.span();
        let span = span.span_context();

        span.is_valid()
            .then(|| (span.trace_id().to_string(), span.span_id().to_string()))
    }

    /// Where the driver `otel` sends the logs.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_logger::OtelDriver;
    /// use opentelemetry::logs::NoopLoggerProvider;
    ///
    /// OtelDriver::set_provider(NoopLoggerProvider::new());
    /// ```
    #[derive(Debug, Clone, Copy)]
    pub struct OtelDriver;

    impl OtelDriver {
        /// Send the logs of the channels of `otel` to a provider of logs of OpenTelemetry,
        /// such as the `SdkLoggerProvider` of `opentelemetry_sdk`. The package `otel` calls
        /// it.
        ///
        /// # Examples
        ///
        /// ```
        /// use athenna_logger::OtelDriver;
        /// use opentelemetry::logs::NoopLoggerProvider;
        ///
        /// OtelDriver::set_provider(NoopLoggerProvider::new());
        /// ```
        pub fn set_provider<P>(provider: P)
        where
            P: LoggerProvider,
            P::Logger: Send + Sync + 'static,
        {
            let logger = provider.logger("athenna-logger");
            let emit: Emit = Box::new(move |message, body, stream| {
                let mut record = logger.create_log_record();

                record.set_event_name("athenna.log");
                record.set_timestamp(message.time());
                record.set_severity_number(severity(message.level()));
                record.set_severity_text(upper(message.level()));
                record.set_body(body);
                record.add_attribute("athenna.log.level", message.level().as_str());
                record.add_attribute(
                    "athenna.log.stream",
                    match stream {
                        Stream::Stdout => "stdout",
                        Stream::Stderr => "stderr",
                    },
                );
                logger.emit(record);
            });

            *EMIT
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(emit);
        }
    }

    /// The driver `otel`.
    pub(crate) struct Otel {
        channel: Channel,
    }

    impl Otel {
        pub(crate) fn new(channel: Channel) -> Self {
            Self { channel }
        }
    }

    impl Driver for Otel {
        fn transport(&self, message: &Message) {
            let emit = EMIT.read().unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(emit) = emit.as_ref() else {
                return;
            };
            let text = self.channel.format(message, true);
            let body = match serde_json::from_str::<Value>(&text) {
                Ok(json @ (Value::Object(_) | Value::Array(_))) => any(json),
                _ => AnyValue::from(text),
            };

            emit(message, body, self.channel.stream_for(message.level()));
        }
    }

    fn severity(level: Level) -> Severity {
        match level {
            Level::Trace => Severity::Trace,
            Level::Debug => Severity::Debug,
            Level::Info => Severity::Info,
            Level::Success => Severity::Info2,
            Level::Warn => Severity::Warn,
            Level::Error => Severity::Error,
            Level::Fatal => Severity::Fatal,
        }
    }

    fn upper(level: Level) -> &'static str {
        match level {
            Level::Trace => "TRACE",
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Success => "SUCCESS",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
            Level::Fatal => "FATAL",
        }
    }

    /// A value of JSON as a value of OpenTelemetry, which has no `null`.
    fn any(value: Value) -> AnyValue {
        match value {
            Value::Null => AnyValue::from(""),
            Value::Bool(value) => AnyValue::Boolean(value),
            Value::Number(number) => match number.as_i64() {
                Some(integer) => AnyValue::Int(integer),
                None => AnyValue::Double(number.as_f64().unwrap_or_default()),
            },
            Value::String(text) => AnyValue::from(text),
            Value::Array(items) => {
                AnyValue::ListAny(Box::new(items.into_iter().map(any).collect()))
            }
            Value::Object(fields) => AnyValue::Map(Box::new(
                fields
                    .into_iter()
                    .filter(|(_, value)| !value.is_null())
                    .map(|(key, value)| (Key::from(key), any(value)))
                    .collect::<HashMap<_, _>>(),
            )),
        }
    }
}
