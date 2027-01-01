use std::cell::Cell;
use std::fmt::Debug;
use std::sync::Mutex;

use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::Interest;
use tracing::{Event, Metadata, Subscriber};
use tracing_log::NormalizeEvent;
use tracing_subscriber::Registry;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;

use crate::{Level, Message};

thread_local! {
    /// Whether this thread is inside a driver, or is a thread of the logger, so the events
    /// that the drivers cause, as the ones of the HTTP client of a webhook, are not logged
    /// again forever.
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

/// Run a function as the logger, so its events and logs are not logged.
pub(crate) fn inside_logger<R>(run: impl FnOnce() -> R) -> R {
    /// Puts back the previous mode, even if `run` panics.
    struct Restore(bool);

    impl Drop for Restore {
        fn drop(&mut self) {
            INSIDE.set(self.0);
        }
    }

    let _restore = Restore(INSIDE.replace(true));

    run()
}

/// Make this whole thread a thread of the logger.
#[cfg(feature = "webhook")]
pub(crate) fn mark_inside_logger() {
    INSIDE.set(true);
}

pub(crate) fn is_inside_logger() -> bool {
    INSIDE.get()
}

/// Collects the fields of a span or an event as JSON. A list and not a map, because each
/// request has a span, and only a log inside it needs the map. The layer keeps it in the
/// span.
#[derive(Default)]
struct Fields(Vec<(&'static str, Value)>);

impl Fields {
    /// The fields as an object. The last value of a repeated name stays.
    fn into_map(self) -> Map<String, Value> {
        self.0
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect()
    }

    fn add_to(&self, map: &mut Map<String, Value>) {
        map.extend(
            self.0
                .iter()
                .map(|(name, value)| ((*name).to_string(), value.clone())),
        );
    }

    fn insert(&mut self, field: &Field, value: Value) {
        let name = match field.name() {
            "message" => "msg",
            // The crate, the file and the line of a log of the crate `log`, which the
            // metadata of the event already has.
            name if name.starts_with("log.") => return,
            name => name,
        };

        self.0.push((name, value));
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.insert(field, Value::String(format!("{value:?}")));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert(field, Value::String(value.to_string()));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, Value::Bool(value));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, Value::from(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, Value::from(value));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.insert(field, Value::from(value));
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.insert(field, Value::String(value.to_string()));
    }
}

/// The layer of `tracing` of Athenna. It keeps the fields of each span, which the logs of
/// `Log::` inside the span receive in `context`, and writes the events of the other crates,
/// as `sqlx` and `h2`, in the default channel, at their own level, filtered by
/// `logging.level` (`LOG_LEVEL`). The logs of the crate `log`, as the ones of `rustls`, come
/// too when [`LoggerProvider`](crate::LoggerProvider) installs it.
///
/// [`LoggerProvider`](crate::LoggerProvider) installs it when the application starts, with
/// the layers of [`Log::add_layer()`](crate::Log::add_layer). A project that installs its
/// own subscriber adds it there.
///
/// # Examples
///
/// ```
/// use athenna_logger::LogLayer;
/// use tracing_subscriber::layer::SubscriberExt;
///
/// let subscriber = tracing_subscriber::registry().with(LogLayer);
///
/// tracing::subscriber::with_default(subscriber, || {
///     let span = tracing::info_span!("request", id = "4bf9");
///     let _inside = span.enter();
///
///     athenna_logger::Log::info("Inside the request");
/// });
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct LogLayer;

impl<S> Layer<S> for LogLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn register_callsite(&self, _: &'static Metadata<'static>) -> Interest {
        // `LOG_LEVEL` may change, as with `Config::set()` in a test.
        Interest::sometimes()
    }

    /// An event passes `LOG_LEVEL`. A span of `info` and above always passes, as the one of
    /// each request, so a log of `Log::` inside it has its fields with any `LOG_LEVEL`. A
    /// span of `debug` or `trace`, as the ones of `h2`, passes `LOG_LEVEL` like an event.
    /// What does not pass is not created, so the layers of `Log::add_layer()` do not
    /// receive it either.
    fn enabled(&self, metadata: &Metadata<'_>, _: Context<'_, S>) -> bool {
        if is_inside_logger() {
            return false;
        }

        let level = metadata.level();

        (metadata.is_span() && *level <= tracing::Level::INFO)
            || crate::registry::with_state(|state, _| {
                state.filter.would_enable(metadata.target(), level)
            })
    }

    /// Every level may pass, because `LOG_LEVEL` may change: `enabled()` decides. Without
    /// it, an empty list of `Log::add_layer()` would say `error`, and hide the rest.
    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::TRACE)
    }

    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        // With room for a field that the span records later, as the route of a request.
        let mut fields = Fields(Vec::with_capacity(attributes.fields().len()));

        attributes.record(&mut fields);

        if let Some(span) = context.span(id) {
            span.extensions_mut().insert(fields);
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, context: Context<'_, S>) {
        let Some(span) = context.span(id) else {
            return;
        };
        let mut fields = Fields(Vec::with_capacity(values.len()));

        // Before the span is locked: the `Debug` of a value may write a log.
        values.record(&mut fields);

        let mut extensions = span.extensions_mut();

        match extensions.get_mut::<Fields>() {
            Some(kept) => kept.0.extend(fields.0),
            None => extensions.insert(fields),
        }
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        if is_inside_logger() {
            return;
        }

        let normalized = event.normalized_metadata();
        let metadata = normalized.as_ref().unwrap_or_else(|| event.metadata());
        let mut fields = Fields::default();

        event.record(&mut fields);

        let mut around = Map::new();

        if let Some(scope) = context.event_scope(event) {
            for span in scope.from_root() {
                if let Some(kept) = span.extensions().get::<Fields>() {
                    kept.add_to(&mut around);
                }
            }
        }

        let location = metadata
            .file()
            .map(|file| format!("{file}:{}", metadata.line().unwrap_or_default()));

        let level = Level::of_tracing(*metadata.level());

        crate::logger::write_event(level, |hider| {
            Message::of_event(
                level,
                fields.into_map(),
                metadata.target(),
                location,
                around,
                hider,
            )
        });
    }
}

/// The fields of the spans around the code that runs now, for a log of `Log::`.
pub(crate) fn current_context() -> Map<String, Value> {
    let mut context = Map::new();

    tracing::dispatcher::get_default(|dispatch| {
        let Some(registry) = dispatch.downcast_ref::<Registry>() else {
            return;
        };
        let Some(id) = dispatch.current_span().id().cloned() else {
            return;
        };
        let Some(span) = registry.span(&id) else {
            return;
        };

        for span in span.scope().from_root() {
            if let Some(kept) = span.extensions().get::<Fields>() {
                kept.add_to(&mut context);
            }
        }
    });

    context
}

type Layers = Vec<Box<dyn Layer<Registry> + Send + Sync>>;

static LAYERS: Mutex<Layers> = Mutex::new(Vec::new());

pub(crate) fn add_layer(layer: impl Layer<Registry> + Send + Sync + 'static) {
    LAYERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(Box::new(layer));
}

/// Install the subscriber of `tracing` with [`LogLayer`] and the layers of
/// `Log::add_layer()`. A subscriber that is already installed, as one of the project,
/// stays.
pub(crate) fn install() {
    let layers = std::mem::take(
        &mut *LAYERS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    );
    // `try_init()` also brings the logs of the crate `log`, as the ones of `rustls`.
    let _ = tracing_subscriber::registry()
        .with(layers)
        .with(LogLayer)
        .try_init();
}
