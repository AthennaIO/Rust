//! How the types of the fields read a JSON value: the strings, the numbers and the rest.

use athenna_common::{Is, Uuid, Value, json};

use crate::Password;
use crate::context::Context;

/// A type that reads itself from a JSON value, and reports the rule that fails.
#[doc(hidden)]
pub trait Input: Sized + Send {
    /// Read the value, or report why it cannot.
    fn read(value: &Value, cx: &mut Context) -> Option<Self>;

    /// The JSON of the value that was read.
    fn write(&self) -> Value;

    /// Tell if the value alone stands for a list of one, as one file of a form sent
    /// without `[]` to a `Vec` of files.
    fn alone(_value: &Value) -> bool {
        false
    }
}

impl Input for String {
    fn read(value: &Value, cx: &mut Context) -> Option<Self> {
        match value {
            Value::String(text) => Some(text.clone()),
            _ => {
                cx.report("string", None);
                None
            }
        }
    }

    fn write(&self) -> Value {
        Value::String(self.clone())
    }
}

impl Input for Password {
    fn read(value: &Value, cx: &mut Context) -> Option<Self> {
        String::read(value, cx).map(Password::new)
    }

    /// The text itself, as it came: the request already had it.
    fn write(&self) -> Value {
        Value::String(self.expose().to_string())
    }
}

impl Input for Value {
    fn read(value: &Value, _: &mut Context) -> Option<Self> {
        Some(value.clone())
    }

    fn write(&self) -> Value {
        self.clone()
    }
}

impl Input for Uuid {
    fn read(value: &Value, cx: &mut Context) -> Option<Self> {
        let found = value
            .as_str()
            .filter(|text| Is::uuid(text))
            .and_then(|text| Uuid::parse_str(text).ok());

        if found.is_none() {
            cx.report("uuid", None);
        }

        found
    }

    fn write(&self) -> Value {
        Value::String(self.to_string())
    }
}

impl Input for bool {
    fn read(value: &Value, cx: &mut Context) -> Option<Self> {
        let found = match value {
            Value::Bool(flag) => Some(*flag),
            Value::Number(number) if number.as_u64() == Some(1) => Some(true),
            Value::Number(number) if number.as_u64() == Some(0) => Some(false),
            Value::String(text) => match text.as_str() {
                "1" | "true" | "on" => Some(true),
                "0" | "false" => Some(false),
                _ => None,
            },
            _ => None,
        };

        if found.is_none() {
            cx.report("boolean", None);
        }

        found
    }

    fn write(&self) -> Value {
        Value::Bool(*self)
    }
}

/// A number read from JSON: a JSON number, or a text with only a number.
enum Read {
    Integer(i128),
    Float(f64),
}

fn number(value: &Value) -> Option<Read> {
    match value {
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Some(Read::Integer(integer.into()))
            } else if let Some(integer) = number.as_u64() {
                Some(Read::Integer(integer.into()))
            } else {
                number
                    .as_f64()
                    .filter(|float| float.is_finite())
                    .map(Read::Float)
            }
        }
        Value::String(text) => {
            let text = text.trim();

            if text.is_empty() {
                return None;
            }

            if let Ok(integer) = text.parse::<i128>() {
                return Some(Read::Integer(integer));
            }

            // Rust also reads `inf` and `NaN`, which are not numbers for who sends a form.
            let digits = text
                .chars()
                .all(|char| char.is_ascii_digit() || "+-.eE".contains(char));

            text.parse::<f64>()
                .ok()
                .filter(|float| digits && float.is_finite())
                .map(Read::Float)
        }
        _ => None,
    }
}

macro_rules! integers {
    ($($kind:ty),*) => {$(
        impl Input for $kind {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            fn read(value: &Value, cx: &mut Context) -> Option<Self> {
                let integer = match number(value) {
                    Some(Read::Integer(integer)) => integer,
                    Some(Read::Float(float)) if float.fract() == 0.0 && float.abs() < 1e38 => float as i128,
                    Some(Read::Float(_)) => {
                        cx.report("without_decimals", None);
                        return None;
                    }
                    None => {
                        cx.report("number", None);
                        return None;
                    }
                };

                match <$kind>::try_from(integer) {
                    Ok(found) => Some(found),
                    Err(_) if integer < 0 && integer < <$kind>::MIN as i128 => {
                        cx.report("min", Some(json!({ "min": <$kind>::MIN })));
                        None
                    }
                    Err(_) => {
                        cx.report("max", Some(json!({ "max": <$kind>::MAX })));
                        None
                    }
                }
            }

            /// A number of JSON, or a text when it is too big for one, as some `u128`.
            #[allow(irrefutable_let_patterns, reason = "`i64::try_from` of an `i8` never fails")]
            fn write(&self) -> Value {
                if let Ok(integer) = i64::try_from(*self) {
                    Value::from(integer)
                } else if let Ok(integer) = u64::try_from(*self) {
                    Value::from(integer)
                } else {
                    Value::String(self.to_string())
                }
            }
        }
    )*};
}

integers!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize
);

macro_rules! floats {
    ($($kind:ty),*) => {$(
        impl Input for $kind {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            fn read(value: &Value, cx: &mut Context) -> Option<Self> {
                let float = match number(value) {
                    Some(Read::Integer(integer)) => integer as f64,
                    Some(Read::Float(float)) => float,
                    None => {
                        cx.report("number", None);
                        return None;
                    }
                };
                let found = float as $kind;

                if found.is_finite() {
                    Some(found)
                } else {
                    cx.report("max", Some(json!({ "max": <$kind>::MAX })));
                    None
                }
            }

            fn write(&self) -> Value {
                serde_json::Number::from_f64(f64::from(*self)).map_or(Value::Null, Value::Number)
            }
        }
    )*};
}

floats!(f32, f64);
