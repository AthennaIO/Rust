//! Reads and validates the parts of a request for `#[derive(RouteSchema)]`, with the feature
//! `validator`.

use athenna_common::{Exception, Result, Value};
use athenna_validator::Validate;
use schemars::JsonSchema;

use crate::forms::join;
use crate::request::RequestParts;
use crate::schema::{Part, Validated};

/// The most problems of one 422, as the validator gives.
const MAX_ERRORS: usize = 100;

/// The deepest that the fields of a JSON Schema are read, so a type that holds itself
/// ends.
const MAX_DEPTH: usize = 32;

impl Part {
    fn name(self) -> &'static str {
        match self {
            Self::Params => "params",
            Self::Query => "query",
            Self::Body => "body",
            Self::Headers => "headers",
        }
    }
}

impl Validated {
    /// Keep the JSON of a part that was validated. The body keeps it as it is. The query
    /// keeps it as text, as `query()` reads it. The parameters and the headers keep their
    /// other keys too, as `host` or a parameter that the type does not have.
    fn set(&mut self, part: Part, written: Value, raw: &Value) {
        match part {
            Part::Body => self.body = Some(written),
            Part::Query => self.query = Some(textual(written)),
            Part::Params => self.params = Some(merged(raw, written)),
            Part::Headers => self.headers = Some(merged(raw, written)),
        }
    }
}

/// The numbers and the booleans of a part as text, as a URL or a header carries them.
fn textual(value: Value) -> Value {
    match value {
        Value::Number(number) => Value::String(number.to_string()),
        Value::Bool(flag) => Value::String(flag.to_string()),
        Value::Array(items) => Value::Array(items.into_iter().map(textual).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, textual(value)))
                .collect(),
        ),
        other => other,
    }
}

/// The keys of `raw`, with the ones that were validated in their place, as text.
fn merged(raw: &Value, written: Value) -> Value {
    let mut fields = raw.as_object().cloned().unwrap_or_default();

    if let Value::Object(written) = textual(written) {
        fields.extend(written);
    }

    Value::Object(fields)
}

/// Reads the parts of a request for `#[derive(RouteSchema)]`, and keeps the problems of
/// every part for one 422.
#[doc(hidden)]
pub struct Reader<'a> {
    request: &'a RequestParts,
    problems: Vec<Value>,
    failure: Option<Exception>,
    validated: Validated,
}

impl<'a> Reader<'a> {
    /// Start reading a request.
    #[must_use]
    #[doc(hidden)]
    pub fn new(request: &'a RequestParts) -> Self {
        Self {
            request,
            problems: Vec::new(),
            failure: None,
            validated: Validated::default(),
        }
    }

    /// Read one part, or keep its problems and give `None`.
    ///
    /// # Errors
    ///
    /// A failure that is not of validation, as a rule of the project that cannot run,
    /// comes as it is.
    #[doc(hidden)]
    pub async fn part<T: Validate>(&mut self, part: Part) -> Result<Option<T>> {
        let raw = self.request.raw(part);

        if part == Part::Body {
            // A slot of one request, written once. The fields are only read when a form
            // goes back to its page, whatever failed.
            let _ = self
                .request
                .write_only
                .set(write_only::<T> as fn() -> Vec<String>);
        }

        match T::validate(raw.clone()).await {
            Ok(value) => {
                self.validated.set(part, value.__to_value(raw), raw);

                Ok(Some(value))
            }
            Err(error) if error.code == "E_VALIDATION_ERROR" => {
                self.problems
                    .extend(error.details.iter().map(|problem| located(problem, part)));
                self.failure.get_or_insert(error);

                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Every part was read.
    ///
    /// # Errors
    ///
    /// A 422 with the problems of every part, when there is one.
    #[doc(hidden)]
    pub fn finish(self) -> Result<()> {
        match self.failure {
            None => {
                // A request is read once, so the slot is empty.
                let _ = self.request.validated.set(Box::new(self.validated));

                Ok(())
            }
            Some(mut failure) => {
                let mut problems = self.problems;

                problems.truncate(MAX_ERRORS);
                failure.details = problems;

                Err(failure)
            }
        }
    }
}

/// A problem of a part, with the part after its field: `{ "field": "id", "in": "params" }`.
fn located(problem: &Value, part: Part) -> Value {
    let Value::Object(fields) = problem else {
        return problem.clone();
    };
    let mut located = serde_json::Map::new();

    for (key, value) in fields {
        located.insert(key.clone(), value.clone());

        if key == "field" {
            located.insert("in".to_string(), Value::from(part.name()));
        }
    }

    located
        .entry("in")
        .or_insert_with(|| Value::from(part.name()));

    Value::Object(located)
}

/// The failure of a part that `Reader` already reported.
#[doc(hidden)]
#[must_use]
pub fn unread() -> Exception {
    Exception::new("A part of the request was not read.")
}

/// The fields of the type that are `writeOnly` in its JSON Schema, as the ones of
/// `Password`, with `*` for the items of a list or a map.
fn write_only<T: JsonSchema>() -> Vec<String> {
    let root = schemars::SchemaGenerator::default().into_root_schema_for::<T>();
    let root = root.as_value();
    let mut paths = Vec::new();

    walk(root, root, "", &mut paths, 0);

    paths
}

/// Look for the `writeOnly` fields of a part of a JSON Schema.
fn walk(root: &Value, schema: &Value, path: &str, paths: &mut Vec<String>, depth: usize) {
    let Value::Object(schema) = schema else {
        return;
    };

    if depth > MAX_DEPTH {
        return;
    }

    if schema.get("writeOnly") == Some(&Value::Bool(true)) {
        if !path.is_empty() && !paths.iter().any(|known| known == path) {
            paths.push(path.to_string());
        }

        return;
    }

    if let Some(Value::String(reference)) = schema.get("$ref")
        && let Some(target) = reference
            .strip_prefix('#')
            .and_then(|pointer| root.pointer(pointer))
    {
        walk(root, target, path, paths, depth + 1);
    }

    for key in ["anyOf", "oneOf", "allOf"] {
        if let Some(Value::Array(options)) = schema.get(key) {
            for option in options {
                walk(root, option, path, paths, depth + 1);
            }
        }
    }

    if let Some(Value::Object(properties)) = schema.get("properties") {
        for (name, property) in properties {
            walk(root, property, &join(path, name), paths, depth + 1);
        }
    }

    for key in ["items", "additionalProperties"] {
        if let Some(inner) = schema.get(key) {
            walk(root, inner, &join(path, "*"), paths, depth + 1);
        }
    }
}
