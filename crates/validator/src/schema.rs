//! The pieces of the JSON Schema that the code of the derives writes.

use std::marker::PhantomData;

use athenna_common::{Enum, Value};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Serialize;
use serde_json::Map;

/// The type of a field, for its schema.
#[doc(hidden)]
pub struct SchemaLeaf<T>(PhantomData<fn() -> T>);

impl<T> SchemaLeaf<T> {
    /// The type `T`.
    #[doc(hidden)]
    pub const fn new() -> Self {
        Self(PhantomData)
    }
}

impl<T> Default for SchemaLeaf<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// An enum with `#[derive(Enum)]`: its values.
#[doc(hidden)]
pub trait SchemaViaEnum {
    /// The schema.
    fn schema(self, generator: &mut SchemaGenerator) -> Schema;
}

impl<T: Enum> SchemaViaEnum for &&&SchemaLeaf<T> {
    fn schema(self, _: &mut SchemaGenerator) -> Schema {
        let values: Vec<&str> = T::VALUES.iter().map(Enum::as_str).collect();

        json_schema!({ "type": "string", "enum": values })
    }
}

/// A type with a schema of its own.
#[doc(hidden)]
pub trait SchemaViaJson {
    /// The schema.
    fn schema(self, generator: &mut SchemaGenerator) -> Schema;
}

impl<T: JsonSchema> SchemaViaJson for &&SchemaLeaf<T> {
    fn schema(self, generator: &mut SchemaGenerator) -> Schema {
        generator.subschema_for::<T>()
    }
}

/// Any other type: any JSON.
#[doc(hidden)]
pub trait SchemaViaAny {
    /// The schema.
    fn schema(self, generator: &mut SchemaGenerator) -> Schema;
}

impl<T> SchemaViaAny for &SchemaLeaf<T> {
    fn schema(self, _: &mut SchemaGenerator) -> Schema {
        json_schema!({})
    }
}

/// The default of a field, for its schema.
#[doc(hidden)]
pub struct DefaultOf<'a, T>(pub &'a T);

/// A default that serde writes.
#[doc(hidden)]
pub trait DefaultViaSerde {
    /// The JSON of the default.
    fn json(self) -> Option<Value>;
}

impl<T: Serialize> DefaultViaSerde for &&DefaultOf<'_, T> {
    fn json(self) -> Option<Value> {
        serde_json::to_value(self.0).ok()
    }
}

/// A default without JSON: the schema does not show it.
#[doc(hidden)]
pub trait DefaultViaNone {
    /// No JSON.
    fn json(self) -> Option<Value>;
}

impl<T> DefaultViaNone for &DefaultOf<'_, T> {
    fn json(self) -> Option<Value> {
        None
    }
}

fn object(schema: &mut Value) -> Option<&mut Map<String, Value>> {
    schema.as_object_mut()
}

fn kind(schema: &Value) -> Option<&str> {
    match schema.get("type") {
        Some(Value::String(kind)) => Some(kind),
        Some(Value::Array(kinds)) => kinds
            .iter()
            .filter_map(Value::as_str)
            .find(|kind| *kind != "null"),
        _ => None,
    }
}

/// Set a keyword.
#[doc(hidden)]
pub fn set(schema: &mut Value, key: &str, value: impl Into<Value>) {
    if let Some(object) = object(schema) {
        object.insert(key.to_string(), value.into());
    }
}

/// `minLength`, `minItems` or `minProperties`, from the type of the schema.
#[doc(hidden)]
pub fn length(schema: &mut Value, side: &str, size: u64) {
    let key = match (kind(schema), side) {
        (Some("array"), "min") => "minItems",
        (Some("array"), _) => "maxItems",
        (Some("object"), "min") => "minProperties",
        (Some("object"), _) => "maxProperties",
        (_, "min") => "minLength",
        _ => "maxLength",
    };
    let current = schema.get(key).and_then(Value::as_u64);
    let size = match (current, side) {
        (Some(current), "min") => current.max(size),
        (Some(current), _) => current.min(size),
        (None, _) => size,
    };

    set(schema, key, size);
}

/// `minimum`, `maximum`, `exclusiveMinimum` or `exclusiveMaximum`, the strictest.
#[allow(clippy::cast_possible_truncation)]
#[doc(hidden)]
pub fn number(schema: &mut Value, key: &str, limit: f64) {
    let current = schema.get(key).and_then(Value::as_f64);
    let limit = match (current, key) {
        (Some(current), "minimum" | "exclusiveMinimum") => current.max(limit),
        (Some(current), _) => current.min(limit),
        (None, _) => limit,
    };
    let shown = if limit.fract() == 0.0 && limit.abs() < 9e15 {
        Value::from(limit as i64)
    } else {
        Value::from(limit)
    };

    set(schema, key, shown);
}

/// A whole number.
#[doc(hidden)]
pub fn integer(schema: &mut Value) {
    if kind(schema) == Some("number") {
        set(schema, "type", "integer");

        // `float` and `double` describe the numbers with decimals.
        if let Some(object) = object(schema) {
            object.remove("format");
        }
    }
}

/// `enum` with the choices.
#[doc(hidden)]
pub fn choices<C: Serialize>(schema: &mut Value, choices: &[C]) {
    let values: Vec<Value> = choices
        .iter()
        .filter_map(|choice| serde_json::to_value(choice).ok())
        .collect();

    set(schema, "enum", values);
}

/// `not` with the choices.
#[doc(hidden)]
pub fn not_in<C: Serialize>(schema: &mut Value, choices: &[C]) {
    let values: Vec<Value> = choices
        .iter()
        .filter_map(|choice| serde_json::to_value(choice).ok())
        .collect();
    let mut not = Map::new();

    not.insert("enum".into(), Value::from(values));
    set(schema, "not", Value::Object(not));
}

/// `const` with the value.
#[doc(hidden)]
pub fn literal<C: Serialize>(schema: &mut Value, expected: &C) {
    if let Ok(value) = serde_json::to_value(expected) {
        set(schema, "const", value);
    }
}

/// An example of the field.
#[doc(hidden)]
pub fn example<C: Serialize>(schema: &mut Value, example: &C) {
    if let Ok(value) = serde_json::to_value(example) {
        set(schema, "examples", Value::Array(vec![value]));
    }
}

/// Accept `null` too.
#[doc(hidden)]
pub fn nullable(schema: &mut Value) {
    let Some(map) = object(schema) else {
        return;
    };

    // `{}` already accepts anything.
    if map.is_empty() {
        return;
    }

    let null = Value::from("null");
    let constant = map.contains_key("const");

    match map.get_mut("type") {
        Some(Value::String(kind)) if !constant => {
            let kind = Value::from(kind.as_str());

            map.insert("type".into(), Value::Array(vec![kind, null]));
        }
        Some(Value::Array(kinds)) if !constant => {
            if !kinds.contains(&null) {
                kinds.push(null);
            }
        }
        _ => {
            let inner = std::mem::take(map);
            let mut null_schema = Map::new();

            null_schema.insert("type".into(), null);
            map.insert(
                "anyOf".into(),
                Value::Array(vec![Value::Object(inner), Value::Object(null_schema)]),
            );

            return;
        }
    }

    if let Some(Value::Array(values)) = map.get_mut("enum")
        && !values.contains(&Value::Null)
    {
        values.push(Value::Null);
    }
}

/// Bring the fields of a flattened struct into its parent, and the other keys that a
/// flattened map keeps.
#[doc(hidden)]
pub fn flatten(
    properties: &mut Map<String, Value>,
    required: &mut Vec<String>,
    additional: &mut Option<Value>,
    schema: Schema,
) {
    let schema = schema.to_value();

    if let Some(extra) = schema.get("additionalProperties")
        && additional.is_none()
    {
        *additional = Some(extra.clone());
    }

    if let Some(Value::Object(inner)) = schema.get("properties") {
        for (name, property) in inner {
            properties.insert(name.clone(), property.clone());
        }
    }

    if let Some(Value::Array(names)) = schema.get("required") {
        for name in names.iter().filter_map(Value::as_str) {
            if !required.iter().any(|known| known == name) {
                required.push(name.to_string());
            }
        }
    }
}
