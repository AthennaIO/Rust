//! What a route answers, from its `#[response(..)]`, and the body that `send()` passes
//! through the schema of its status.
//!
//! A field that the schema does not have stays out, and a body that does not fit the
//! schema is sent as it is.

use std::sync::Arc;

use athenna_common::Value;
use schemars::SchemaGenerator;
use schemars::generate::SchemaSettings;
use serde_json::Map;

use crate::schema::{Answer, Status};

/// Deeper than this, the body is sent as it is.
const MAX_DEPTH: usize = 128;

/// Where the schemas of the generator keep the ones with a name.
const DEFINITIONS: &str = "#/$defs/";

/// The schemas of the answers of a route, by status.
#[derive(Debug)]
pub(crate) struct Answers {
    schemas: Vec<(Status, Value)>,
    definitions: Map<String, Value>,
}

impl Answers {
    /// The schemas of the answers with a type, or `None` when no answer has one.
    pub(crate) fn build(answers: &[Answer]) -> Option<Arc<Self>> {
        if answers.iter().all(|answer| answer.schema.is_none()) {
            return None;
        }

        let mut generator = SchemaGenerator::new(SchemaSettings::draft2020_12());
        let schemas = answers
            .iter()
            .filter_map(|answer| {
                let schema = answer.schema?;

                Some((answer.status, schema(&mut generator).to_value()))
            })
            .collect();
        let definitions = generator.take_definitions(true);

        Some(Arc::new(Self {
            schemas,
            definitions,
        }))
    }

    /// The body parsed by the schema of the status: the one of the status, then the one
    /// of its range, then `default`. `None` when there is no schema, or the body does not
    /// fit it, so it is sent as it is.
    pub(crate) fn parse(&self, status: u16, body: &Value) -> Option<Value> {
        let find = |wanted: Status| {
            self.schemas
                .iter()
                .find(|(status, _)| *status == wanted)
                .map(|(_, schema)| schema)
        };
        let schema = find(Status::Code(status))
            .or_else(|| find(Status::Range(status / 100)))
            .or_else(|| find(Status::Default))?;

        self.value(schema, body, 0)
    }

    fn value(&self, schema: &Value, value: &Value, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }

        let schema = match schema {
            Value::Bool(fits) => return fits.then(|| value.clone()),
            Value::Object(schema) => schema,
            _ => return Some(value.clone()),
        };

        if let Some(Value::String(reference)) = schema.get("$ref") {
            let named = reference
                .strip_prefix(DEFINITIONS)
                .map(|name| name.replace("~1", "/").replace("~0", "~"))?;

            return self.value(self.definitions.get(&named)?, value, depth + 1);
        }

        if let Some(Value::Array(branches)) = schema.get("anyOf").or_else(|| schema.get("oneOf")) {
            return branches
                .iter()
                .find_map(|branch| self.value(branch, value, depth + 1));
        }

        if let Some(Value::Array(branches)) = schema.get("allOf") {
            let mut merged: Option<Value> = None;

            for branch in branches {
                let parsed = self.value(branch, value, depth + 1)?;

                merged = Some(match (merged, parsed) {
                    (Some(Value::Object(mut fields)), Value::Object(more)) => {
                        for (key, field) in more {
                            fields.entry(key).or_insert(field);
                        }

                        Value::Object(fields)
                    }
                    (_, parsed) => parsed,
                });
            }

            return merged.or_else(|| Some(value.clone()));
        }

        if let Some(Value::Array(options)) = schema.get("enum")
            && !options.contains(value)
        {
            return None;
        }

        if let Some(constant) = schema.get("const")
            && constant != value
        {
            return None;
        }

        if let Some(kinds) = schema.get("type")
            && !fits(kinds, value)
        {
            return None;
        }

        match value {
            Value::Object(fields) => self.object(schema, fields, depth),
            Value::Array(items) => self.array(schema, items, depth),
            Value::String(text) => {
                let size = text.chars().count() as u64;

                within(schema, "minLength", "maxLength", size).then(|| value.clone())
            }
            Value::Number(number) => number_fits(schema, number).then(|| value.clone()),
            _ => Some(value.clone()),
        }
    }

    fn object(
        &self,
        schema: &Map<String, Value>,
        fields: &Map<String, Value>,
        depth: usize,
    ) -> Option<Value> {
        let properties = schema.get("properties").and_then(Value::as_object);
        let others = schema.get("additionalProperties");

        if let Some(Value::Array(required)) = schema.get("required")
            && required
                .iter()
                .filter_map(Value::as_str)
                .any(|name| !fields.contains_key(name))
        {
            return None;
        }

        let mut parsed = Map::new();

        for (key, field) in fields {
            match properties.and_then(|properties| properties.get(key)) {
                Some(property) => {
                    parsed.insert(key.clone(), self.value(property, field, depth + 1)?);
                }
                None => match others {
                    // An object with fields of its own leaves the others out, as `z.object()`.
                    None if properties.is_some() => {}
                    None | Some(Value::Bool(true)) => {
                        parsed.insert(key.clone(), field.clone());
                    }
                    Some(Value::Bool(_)) => return None,
                    Some(other) => {
                        parsed.insert(key.clone(), self.value(other, field, depth + 1)?);
                    }
                },
            }
        }

        Some(Value::Object(parsed))
    }

    fn array(&self, schema: &Map<String, Value>, items: &[Value], depth: usize) -> Option<Value> {
        if !within(schema, "minItems", "maxItems", items.len() as u64) {
            return None;
        }

        let first = schema
            .get("prefixItems")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let rest = schema.get("items");

        items
            .iter()
            .enumerate()
            .map(|(index, item)| match first.get(index).or(rest) {
                Some(each) => self.value(each, item, depth + 1),
                None => Some(item.clone()),
            })
            .collect::<Option<Vec<Value>>>()
            .map(Value::Array)
    }
}

/// The value is of one of the types of the schema.
fn fits(kinds: &Value, value: &Value) -> bool {
    let fits_one = |kind: &str| match (kind, value) {
        ("null", Value::Null)
        | ("boolean", Value::Bool(_))
        | ("object", Value::Object(_))
        | ("array", Value::Array(_))
        | ("string", Value::String(_))
        | ("number", Value::Number(_)) => true,
        ("integer", Value::Number(number)) => {
            number.is_i64()
                || number.is_u64()
                || number.as_f64().is_some_and(|float| float.fract() == 0.0)
        }
        _ => false,
    };

    match kinds {
        Value::String(kind) => fits_one(kind),
        Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).any(fits_one),
        _ => true,
    }
}

/// A size within the limits of the schema, as `minLength` and `maxLength`.
fn within(schema: &Map<String, Value>, min: &str, max: &str, size: u64) -> bool {
    let at_least = schema
        .get(min)
        .and_then(Value::as_u64)
        .is_none_or(|min| size >= min);
    let at_most = schema
        .get(max)
        .and_then(Value::as_u64)
        .is_none_or(|max| size <= max);

    at_least && at_most
}

/// A number within `minimum`, `maximum`, `exclusiveMinimum` and `exclusiveMaximum`.
fn number_fits(schema: &Map<String, Value>, number: &serde_json::Number) -> bool {
    let Some(value) = number.as_f64() else {
        return true;
    };
    let limit = |key: &str| schema.get(key).and_then(Value::as_f64);

    limit("minimum").is_none_or(|min| value >= min)
        && limit("maximum").is_none_or(|max| value <= max)
        && limit("exclusiveMinimum").is_none_or(|min| value > min)
        && limit("exclusiveMaximum").is_none_or(|max| value < max)
}
