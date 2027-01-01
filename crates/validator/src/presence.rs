//! When an `Option` becomes required, from the other fields of the same object.

use athenna_common::Value;
use serde_json::Map;

fn exists(object: &Map<String, Value>, name: &str) -> bool {
    object.get(name).is_some_and(|value| !value.is_null())
}

fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text
            .trim()
            .parse()
            .ok()
            .filter(|number: &f64| number.is_finite()),
        _ => None,
    }
}

/// The field `other` compared with a value: `=`, `!=`, `in`, `not_in`, `>`, `<`, `>=` or `<=`.
#[doc(hidden)]
pub fn when(other: Option<&Value>, operator: &str, value: &Value) -> bool {
    let other = other.filter(|other| !other.is_null());

    match operator {
        "=" => other == Some(value),
        "!=" => other != Some(value),
        "in" => other.is_some_and(|other| {
            value
                .as_array()
                .is_some_and(|choices| choices.contains(other))
        }),
        "not_in" => !other.is_some_and(|other| {
            value
                .as_array()
                .is_some_and(|choices| choices.contains(other))
        }),
        _ => {
            let (Some(left), Some(right)) = (other.and_then(as_number), as_number(value)) else {
                return false;
            };

            match operator {
                ">" => left > right,
                "<" => left < right,
                ">=" => left >= right,
                "<=" => left <= right,
                _ => false,
            }
        }
    }
}

/// Every field exists.
#[doc(hidden)]
pub fn all_exist(object: &Map<String, Value>, names: &[&str]) -> bool {
    names.iter().all(|name| exists(object, name))
}

/// One of the fields exists.
#[doc(hidden)]
pub fn any_exists(object: &Map<String, Value>, names: &[&str]) -> bool {
    names.iter().any(|name| exists(object, name))
}

/// Every field is missing.
#[doc(hidden)]
pub fn all_missing(object: &Map<String, Value>, names: &[&str]) -> bool {
    names.iter().all(|name| !exists(object, name))
}

/// One of the fields is missing.
#[doc(hidden)]
pub fn any_missing(object: &Map<String, Value>, names: &[&str]) -> bool {
    names.iter().any(|name| !exists(object, name))
}
