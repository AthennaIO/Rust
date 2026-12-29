//! Compare JSON values the way a person reads them: `20` and `20.0` are the same number.
//!
//! The `==` of `serde_json` says they are different, because one is an integer and the
//! other is not.

use std::cmp::Ordering;

use serde_json::{Number, Value};

/// Check if two values are the same, in any depth.
///
/// Objects are the same when they have the same keys and values, in any order.
pub(crate) fn same(first: &Value, second: &Value) -> bool {
    match (first, second) {
        (Value::Number(first), Value::Number(second)) => {
            compare_numbers(first, second) == Some(Ordering::Equal)
        }
        (Value::Array(first), Value::Array(second)) => {
            first.len() == second.len()
                && first
                    .iter()
                    .zip(second)
                    .all(|(first, second)| same(first, second))
        }
        (Value::Object(first), Value::Object(second)) => {
            first.len() == second.len()
                && first
                    .iter()
                    .all(|(key, value)| second.get(key).is_some_and(|other| same(value, other)))
        }
        _ => first == second,
    }
}

/// Put two numbers or two texts in order. Other values have no order.
pub(crate) fn order(first: &Value, second: &Value) -> Option<Ordering> {
    match (first, second) {
        (Value::Number(first), Value::Number(second)) => compare_numbers(first, second),
        (Value::String(first), Value::String(second)) => Some(first.cmp(second)),
        _ => None,
    }
}

/// Integers are compared as integers, so large identifiers never lose precision. Only a
/// number with decimals is compared as `f64`.
fn compare_numbers(first: &Number, second: &Number) -> Option<Ordering> {
    if let (Some(first), Some(second)) = (first.as_i64(), second.as_i64()) {
        return Some(first.cmp(&second));
    }

    if let (Some(first), Some(second)) = (first.as_u64(), second.as_u64()) {
        return Some(first.cmp(&second));
    }

    // An integer below zero and another one above the largest `i64`.
    if !first.is_f64() && !second.is_f64() {
        return Some(if first.is_i64() {
            Ordering::Less
        } else {
            Ordering::Greater
        });
    }

    first.as_f64()?.partial_cmp(&second.as_f64()?)
}
