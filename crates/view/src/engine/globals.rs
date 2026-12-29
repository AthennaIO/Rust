//! The globals of JavaScript that a template may use, as `JSON.stringify` and `Math.max`.
//!
//! Only plain functions over values exist here: nothing reads the process, the files or
//! the network.

use std::fmt::Write as _;
use std::sync::Arc;

use indexmap::IndexMap;

use super::eval::{Budget, Function, Result};
use super::number::{float_to_string, is_js_space, parse_js_number};
use super::value::{MAX_NESTING, Value, ordered, own_entries};

/// The global of JavaScript with this name.
pub(crate) fn javascript(name: &str) -> Option<Value> {
    Some(match name {
        "NaN" => Value::number(f64::NAN),
        "Infinity" => Value::number(f64::INFINITY),
        "JSON" => object([
            ("stringify", Function::metered("stringify", stringify)),
            ("parse", Function::native("parse", parse)),
        ]),
        "Math" => math(),
        "Object" => object([
            (
                "keys",
                Function::native("keys", |arguments| {
                    Ok(Value::array(
                        entries(&arguments)
                            .into_iter()
                            .map(|(key, _)| Value::String(key))
                            .collect(),
                    ))
                }),
            ),
            (
                "values",
                Function::native("values", |arguments| {
                    Ok(Value::array(
                        entries(&arguments)
                            .into_iter()
                            .map(|(_, value)| value)
                            .collect(),
                    ))
                }),
            ),
            (
                "entries",
                Function::native("entries", |arguments| {
                    Ok(Value::array(
                        entries(&arguments)
                            .into_iter()
                            .map(|(key, value)| Value::array(vec![Value::String(key), value]))
                            .collect(),
                    ))
                }),
            ),
            ("fromEntries", Function::native("fromEntries", from_entries)),
            ("assign", Function::native("assign", assign)),
        ]),
        "Array" => object([
            (
                "isArray",
                Function::native("isArray", |arguments| {
                    Ok(Value::Bool(matches!(
                        arguments.first(),
                        Some(Value::Array(_))
                    )))
                }),
            ),
            (
                "from",
                Function::native("from", |arguments| {
                    Ok(Value::array(match arguments.first() {
                        Some(Value::Array(items)) => items.borrow().to_vec(),
                        Some(Value::String(text)) => text
                            .chars()
                            .map(|char| Value::string(char.to_string()))
                            .collect(),
                        _ => Vec::new(),
                    }))
                }),
            ),
        ]),
        "String" => Function::native("String", |arguments| {
            Ok(Value::string(
                arguments
                    .first()
                    .map(Value::to_js_string)
                    .unwrap_or_default(),
            ))
        }),
        "Number" => Function::native("Number", |arguments| {
            Ok(Value::number(
                arguments.first().map_or(0.0, Value::to_number),
            ))
        }),
        "Boolean" => Function::native("Boolean", |arguments| {
            Ok(Value::Bool(arguments.first().is_some_and(Value::truthy)))
        }),
        "parseInt" => Function::native("parseInt", parse_int),
        "parseFloat" => Function::native("parseFloat", |arguments| {
            Ok(Value::number(parse_float(&first_text(&arguments))))
        }),
        "isNaN" => Function::native("isNaN", |arguments| {
            Ok(Value::Bool(
                arguments
                    .first()
                    .map_or(f64::NAN, Value::to_number)
                    .is_nan(),
            ))
        }),
        "isFinite" => Function::native("isFinite", |arguments| {
            Ok(Value::Bool(
                arguments
                    .first()
                    .map_or(f64::NAN, Value::to_number)
                    .is_finite(),
            ))
        }),
        "encodeURIComponent" => Function::native("encodeURIComponent", |arguments| {
            Ok(Value::string(encode_uri_component(&first_text(&arguments))))
        }),
        "decodeURIComponent" => Function::native("decodeURIComponent", |arguments| {
            decode_uri_component(&first_text(&arguments)).map(Value::string)
        }),
        _ => return None,
    })
}

/// An object with these functions or values.
fn object<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::object(
        entries
            .into_iter()
            .map(|(key, value)| (Arc::from(key), value))
            .collect(),
    )
}

/// The text of the first argument, `"undefined"` without one.
fn first_text(arguments: &[Value]) -> String {
    arguments
        .first()
        .map_or_else(|| "undefined".into(), Value::to_js_string)
}

fn math() -> Value {
    let unary = |name: &'static str, apply: fn(f64) -> f64| {
        (
            name,
            Function::native(name, move |arguments: Vec<Value>| {
                Ok(Value::number(apply(
                    arguments.first().map_or(f64::NAN, Value::to_number),
                )))
            }),
        )
    };

    object([
        ("PI", Value::number(std::f64::consts::PI)),
        ("E", Value::number(std::f64::consts::E)),
        unary("abs", f64::abs),
        unary("ceil", f64::ceil),
        unary("floor", f64::floor),
        unary("sqrt", f64::sqrt),
        unary("trunc", f64::trunc),
        unary("round", |value| {
            // JavaScript rounds a half up, to the larger number: `-2.5` is `-2`.
            let floor = value.floor();

            if value - floor >= 0.5 {
                floor + 1.0
            } else {
                floor
            }
        }),
        unary("sign", |value| {
            if value.is_nan() || value == 0.0 {
                value
            } else {
                value.signum()
            }
        }),
        (
            "pow",
            Function::native("pow", |arguments| {
                let number = |index: usize| arguments.get(index).map_or(f64::NAN, Value::to_number);

                Ok(Value::number(number(0).powf(number(1))))
            }),
        ),
        (
            "max",
            Function::native("max", |arguments| {
                Ok(Value::number(extreme(
                    &arguments,
                    f64::NEG_INFINITY,
                    f64::max,
                )))
            }),
        ),
        (
            "min",
            Function::native("min", |arguments| {
                Ok(Value::number(extreme(&arguments, f64::INFINITY, f64::min)))
            }),
        ),
    ])
}

/// `Math.max` and `Math.min`: `NaN` when one argument is not a number.
fn extreme(arguments: &[Value], start: f64, pick: fn(f64, f64) -> f64) -> f64 {
    let mut result = start;

    for argument in arguments {
        let number = argument.to_number();

        if number.is_nan() {
            return f64::NAN;
        }

        result = pick(result, number);
    }

    result
}

/// The keys and values of the first argument, as `Object.entries` reads them.
fn entries(arguments: &[Value]) -> Vec<(Arc<str>, Value)> {
    arguments.first().map(own_entries).unwrap_or_default()
}

fn from_entries(arguments: Vec<Value>) -> Result<Value> {
    let Some(Value::Array(pairs)) = arguments.first() else {
        return Err("Object.fromEntries needs a list of [key, value] pairs".into());
    };
    let mut entries = IndexMap::new();

    for pair in pairs.borrow().iter() {
        let Value::Array(pair) = pair else {
            return Err(format!(
                "Iterator value {} is not an entry object",
                pair.to_js_string()
            ));
        };
        let pair = pair.borrow();
        let key = pair
            .first()
            .map(Value::to_js_string)
            .unwrap_or_else(|| "undefined".into());

        entries.insert(Arc::from(key), pair.get(1).cloned().unwrap_or_default());
    }

    Ok(Value::object(entries))
}

fn assign(arguments: Vec<Value>) -> Result<Value> {
    let mut arguments = arguments.into_iter();
    let target = arguments.next().unwrap_or_default();
    let Value::Object(object) = &target else {
        return Err("Object.assign needs an object".into());
    };

    for source in arguments {
        if let Value::Object(source) = &source {
            // `Object.assign(user, user)` reads and writes the same object.
            let pairs = ordered(&source.borrow());

            object.borrow_mut().extend(pairs);
        }
    }

    Ok(target)
}

/// `JSON.stringify(value, null, indent)`.
pub(crate) fn stringify(arguments: Vec<Value>, budget: &mut Budget) -> Result<Value> {
    let value = arguments.first().cloned().unwrap_or_default();

    if !arguments.get(1).is_none_or(Value::is_nullish) {
        return Err("JSON.stringify with a replacer is not supported in a template".into());
    }

    let indent = match arguments.get(2) {
        Some(Value::Number(number)) => " ".repeat(number.float().clamp(0.0, 10.0) as usize),
        Some(Value::String(text)) => text.chars().take(10).collect(),
        _ => String::new(),
    };
    let mut text = String::new();

    if write_json(&value, &indent, 0, &mut Vec::new(), &mut text, budget)? {
        Ok(Value::string(text))
    } else {
        Ok(Value::Undefined)
    }
}

/// Write a value as JSON. `false` when it has no JSON, as `undefined`. Each value is a step
/// of the budget, and the text stays within its limit, even for a value that holds the same
/// list many times.
fn write_json(
    value: &Value,
    indent: &str,
    depth: usize,
    seen: &mut Vec<usize>,
    text: &mut String,
    budget: &mut Budget,
) -> Result<bool> {
    budget.charge(1)?;
    budget.text(text.len())?;

    let newline = |text: &mut String, depth: usize| {
        if !indent.is_empty() {
            text.push('\n');
            text.push_str(&indent.repeat(depth));
        }
    };

    match value {
        Value::Undefined | Value::Function(_) => return Ok(false),
        Value::Null => text.push_str("null"),
        Value::Bool(value) => text.push_str(if *value { "true" } else { "false" }),
        Value::Number(number) => {
            let number = number.float();

            text.push_str(&if number.is_finite() {
                float_to_string(number)
            } else {
                "null".into()
            });
        }
        Value::String(value) | Value::Safe(value) => write_json_string(value, text),
        // A promise has no keys of its own.
        Value::Promise(_) => text.push_str("{}"),
        Value::Array(_) | Value::Object(_) => {
            let address = match value {
                Value::Array(list) => std::rc::Rc::as_ptr(list).addr(),
                Value::Object(object) => std::rc::Rc::as_ptr(object).addr(),
                _ => 0,
            };

            if seen.contains(&address) {
                return Err("Converting circular structure to JSON".into());
            }

            if seen.len() >= MAX_NESTING {
                return Err("The value is nested too deeply to convert to JSON".into());
            }

            seen.push(address);

            if let Value::Array(list) = value {
                let items = list.borrow().to_vec();

                text.push('[');

                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        text.push(',');
                    }

                    newline(text, depth + 1);

                    if !write_json(item, indent, depth + 1, seen, text, budget)? {
                        text.push_str("null");
                    }
                }

                if !items.is_empty() {
                    newline(text, depth);
                }

                text.push(']');
            } else if let Value::Object(object) = value {
                let pairs = ordered(&object.borrow());
                let separator = if indent.is_empty() { ":" } else { ": " };
                let mut first = true;

                text.push('{');

                for (key, item) in pairs {
                    let mark = text.len();

                    if !first {
                        text.push(',');
                    }

                    newline(text, depth + 1);
                    write_json_string(&key, text);
                    text.push_str(separator);

                    if write_json(&item, indent, depth + 1, seen, text, budget)? {
                        first = false;
                    } else {
                        text.truncate(mark);
                    }
                }

                if !first {
                    newline(text, depth);
                }

                text.push('}');
            }

            seen.pop();
        }
    }

    Ok(true)
}

fn write_json_string(value: &str, text: &mut String) {
    text.push('"');

    for char in value.chars() {
        match char {
            '"' => text.push_str("\\\""),
            '\\' => text.push_str("\\\\"),
            '\n' => text.push_str("\\n"),
            '\r' => text.push_str("\\r"),
            '\t' => text.push_str("\\t"),
            '\u{8}' => text.push_str("\\b"),
            '\u{c}' => text.push_str("\\f"),
            char if (char as u32) < 0x20 => {
                let _ = write!(text, "\\u{:04x}", char as u32);
            }
            char => text.push(char),
        }
    }

    text.push('"');
}

/// `JSON.parse(text)`.
fn parse(arguments: Vec<Value>) -> Result<Value> {
    let text = first_text(&arguments);
    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| format!("{error} in JSON"))?;

    Ok(Value::from_json(&json))
}

/// `parseInt(text, radix)`: the digits at the start, `NaN` without any.
pub(crate) fn parse_int(arguments: Vec<Value>) -> Result<Value> {
    let text = first_text(&arguments);
    let text = text.trim_start_matches(is_js_space);
    let (negative, text) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let mut radix = match arguments.get(1).map(Value::to_number) {
        Some(radix) if radix.is_finite() && radix.trunc() != 0.0 => radix.trunc() as i64,
        _ => 0,
    };
    let mut text = text;

    if (radix == 0 || radix == 16)
        && let Some(rest) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))
    {
        text = rest;
        radix = 16;
    }

    if radix == 0 {
        radix = 10;
    }

    if !(2..=36).contains(&radix) {
        return Ok(Value::number(f64::NAN));
    }

    let radix = radix as u32;
    let mut value: f64 = 0.0;
    let mut any = false;

    for char in text.chars() {
        let Some(digit) = char.to_digit(radix) else {
            break;
        };

        value = value * f64::from(radix) + f64::from(digit);
        any = true;
    }

    if !any {
        return Ok(Value::number(f64::NAN));
    }

    Ok(Value::number(if negative { -value } else { value }))
}

/// `parseFloat(text)`: the longest number at the start, `NaN` without one.
fn parse_float(text: &str) -> f64 {
    let text = text.trim_start_matches(is_js_space);

    for infinity in ["Infinity", "+Infinity", "-Infinity"] {
        if text.starts_with(infinity) {
            return parse_js_number(infinity);
        }
    }

    let bytes = text.as_bytes();
    let mut end = 0;
    let mut longest = None;

    if matches!(bytes.first(), Some(b'+' | b'-')) {
        end = 1;
    }

    let mut seen_point = false;
    let mut seen_digit = false;

    while end < bytes.len() {
        match bytes[end] {
            b'0'..=b'9' => {
                seen_digit = true;
                longest = Some(end + 1);
            }
            b'.' if !seen_point => seen_point = true,
            b'e' | b'E' if seen_digit => {
                let mut exponent = end + 1;

                if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
                    exponent += 1;
                }

                let digits = bytes[exponent..]
                    .iter()
                    .take_while(|byte| byte.is_ascii_digit())
                    .count();

                if digits > 0 {
                    longest = Some(exponent + digits);
                }

                break;
            }
            _ => break,
        }

        end += 1;
    }

    longest.map_or(f64::NAN, |end| text[..end].parse().unwrap_or(f64::NAN))
}

/// `encodeURIComponent(text)`.
fn encode_uri_component(text: &str) -> String {
    let mut encoded = String::new();

    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }

    encoded
}

/// `decodeURIComponent(text)`.
fn decode_uri_component(text: &str) -> Result<String> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = text.get(index + 1..index + 3).ok_or("URI malformed")?;
            let byte = u8::from_str_radix(hex, 16).map_err(|_| "URI malformed")?;

            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }

    String::from_utf8(decoded).map_err(|_| "URI malformed".into())
}
