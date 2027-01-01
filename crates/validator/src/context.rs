//! What a validation keeps while it reads the data: where it is and what failed.

use std::sync::Arc;

use athenna_common::{Exception, Result, Value};
use athenna_config::{Config, Section};
use serde_json::Map;
use smallvec::SmallVec;

use crate::{FieldError, ValidationError, ValidatorConfig, messages};

/// A part of the path of a field.
#[derive(Debug, Clone)]
pub(crate) enum Segment {
    /// A field of a struct, whose name the derive writes.
    Field(&'static str),
    /// A key of a map, or a field that the struct does not know.
    Key(String),
    Index(usize),
}

impl Segment {
    pub(crate) fn name(&self) -> String {
        match self {
            Self::Field(name) => (*name).to_string(),
            Self::Key(key) => key.clone(),
            Self::Index(index) => index.to_string(),
        }
    }
}

/// How many problems a [`ValidationError`] has at most.
pub(crate) const MAX_ERRORS: usize = 100;

/// The state of one validation. The code of `#[derive(Validate)]` uses it.
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct Context {
    root: Arc<Value>,
    path: SmallVec<[Segment; 4]>,
    errors: Vec<FieldError>,
    /// Every problem found, also the ones past the limit of `errors`.
    failures: usize,
    failure: Option<Exception>,
    config: Option<Section<ValidatorConfig>>,
    flatten: bool,
}

impl Context {
    /// A context at the root of the data.
    #[doc(hidden)]
    pub fn new(root: Arc<Value>) -> Self {
        Self {
            root,
            ..Self::default()
        }
    }

    /// The whole data, so a rule of the project may read the siblings of its field.
    pub(crate) fn root(&self) -> Arc<Value> {
        Arc::clone(&self.root)
    }

    /// The segments of the path of the current field.
    pub(crate) fn segments(&self) -> &[Segment] {
        &self.path
    }

    /// Report a rule of the project that failed in a path.
    pub(crate) fn report_at(&mut self, path: &[Segment], rule: &str, message: &str) {
        self.push(|cx| cx.error(path, rule, message, None));
    }

    /// Go into a field of a struct.
    #[doc(hidden)]
    pub fn push_field(&mut self, name: &'static str) {
        self.path.push(Segment::Field(name));
    }

    /// Go into a key of a map.
    #[doc(hidden)]
    pub fn push_key(&mut self, key: &str) {
        self.path.push(Segment::Key(key.to_string()));
    }

    /// Go into an item of a list.
    #[doc(hidden)]
    pub fn push_index(&mut self, index: usize) {
        self.path.push(Segment::Index(index));
    }

    /// Go back to the parent.
    #[doc(hidden)]
    pub fn pop(&mut self) {
        self.path.pop();
    }

    /// How many problems were found until now.
    #[doc(hidden)]
    pub fn errors_len(&self) -> usize {
        self.failures
    }

    fn push(&mut self, error: impl FnOnce(&mut Self) -> FieldError) {
        self.failures += 1;

        // A list of thousands of wrong items would make an answer thousands of times
        // larger than the data. The first problems are enough to fix the data.
        if self.errors.len() < MAX_ERRORS {
            let error = error(self);
            self.errors.push(error);
        }
    }

    /// A rule could not run, as when the database is down. The validation stops and
    /// returns this error instead of a `422`.
    #[doc(hidden)]
    pub fn fail(&mut self, error: Exception) {
        if self.failure.is_none() {
            self.failure = Some(error);
        }
    }

    /// A rule could not run.
    #[doc(hidden)]
    pub fn failed(&self) -> bool {
        self.failure.is_some()
    }

    /// The next struct read is flattened in its parent.
    #[doc(hidden)]
    pub fn flatten_next(&mut self) {
        self.flatten = true;
    }

    /// The struct being read is flattened in its parent.
    #[doc(hidden)]
    pub fn take_flatten(&mut self) -> bool {
        std::mem::take(&mut self.flatten)
    }

    /// Report a rule that failed in the current field, with its default message.
    #[doc(hidden)]
    pub fn report(&mut self, rule: &'static str, meta: Option<Value>) {
        self.report_with(rule, messages::default(rule), meta);
    }

    /// Report a rule that failed in the current field, with a message of its own.
    #[doc(hidden)]
    pub fn report_with(&mut self, rule: &str, message: &str, meta: Option<Value>) {
        self.push(|cx| cx.error(&cx.path.clone(), rule, message, meta));
    }

    /// The path of the current field, as `address.city`.
    #[doc(hidden)]
    pub fn path(&self) -> String {
        join(&self.path)
    }

    /// The name of the current field, its last segment.
    #[doc(hidden)]
    pub fn name(&self) -> String {
        self.path.last().map(Segment::name).unwrap_or_default()
    }

    /// The result of the validation.
    ///
    /// # Errors
    ///
    /// Fails with the error of a rule that could not run, or with a [`ValidationError`]
    /// with the problems found.
    #[doc(hidden)]
    pub fn finish<T>(self, value: Option<T>) -> Result<T> {
        if let Some(failure) = self.failure {
            return Err(failure);
        }

        match value {
            Some(value) if self.failures == 0 => Ok(value),
            _ if self.failures == 0 => {
                Err(ValidationError::field("", "The data is invalid").into())
            }
            _ => Err(ValidationError {
                errors: self.errors,
            }
            .into()),
        }
    }

    fn error(
        &mut self,
        path: &[Segment],
        rule: &str,
        message: &str,
        meta: Option<Value>,
    ) -> FieldError {
        let field = join(path);
        let name = path
            .last()
            .map_or_else(|| "data".to_string(), Segment::name);
        let config = self
            .config
            .get_or_insert_with(Config::get::<ValidatorConfig>);
        let messages = &config.messages;
        let custom = if messages.is_empty() {
            None
        } else {
            let wildcard = wildcard(path);

            messages
                .get(&format!("{field}.{rule}"))
                .or_else(|| messages.get(&format!("{wildcard}.{rule}")))
                .or_else(|| messages.get(rule))
        };
        let template = custom.map_or(message, String::as_str);
        let text = messages::fill(template, |key| match key {
            "field" => Some(name.clone()),
            _ => meta.as_ref().and_then(|meta| meta.get(key)).map(shown),
        });

        FieldError {
            message: text,
            rule: rule.to_string(),
            field,
            index: match path.last() {
                Some(Segment::Index(index)) => Some(*index),
                _ => None,
            },
            meta,
        }
    }
}

/// A value of the meta in a message: a text without quotes, and a list split by commas.
fn shown(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(shown).collect::<Vec<_>>().join(","),
        other => other.to_string(),
    }
}

pub(crate) fn join(path: &[Segment]) -> String {
    let mut text = String::new();

    for (position, segment) in path.iter().enumerate() {
        if position > 0 {
            text.push('.');
        }

        match segment {
            Segment::Field(name) => text.push_str(name),
            Segment::Key(key) => text.push_str(key),
            Segment::Index(index) => text.push_str(&index.to_string()),
        }
    }

    text
}

/// The path with `*` in place of the positions of the lists, as `items.*.name`.
fn wildcard(path: &[Segment]) -> String {
    let wild: Vec<Segment> = path
        .iter()
        .map(|segment| match segment {
            Segment::Index(_) => Segment::Key("*".into()),
            key => key.clone(),
        })
        .collect();

    join(&wild)
}

/// A shortcut for the code of the derive: the object around a field.
#[doc(hidden)]
pub type Object = Map<String, Value>;
