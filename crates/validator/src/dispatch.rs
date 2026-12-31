//! How the derive reads the type of a field, chosen when the project compiles.
//!
//! The derive calls `(&&&&Leaf::<T>::new()).read(...)`. Rust picks the first trait, from
//! the most references to the fewest, that the type implements: a struct with
//! `Validate`, a type of `Input`, an enum with `#[derive(Enum)]`, and at last any type
//! that serde reads. `write(...)` goes the other way, to the JSON of the value.

use std::future::{Future, Ready, ready};
use std::marker::PhantomData;
use std::pin::Pin;

use athenna_common::{Enum, Value, json};
use serde::de::DeserializeOwned;

use crate::Validate;
use crate::context::Context;
use crate::input::Input;

/// The type of a field, without a value.
#[doc(hidden)]
pub struct Leaf<T>(PhantomData<fn() -> T>);

impl<T> Leaf<T> {
    /// The type `T`.
    #[doc(hidden)]
    pub const fn new() -> Self {
        Self(PhantomData)
    }
}

impl<T> Default for Leaf<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// The future of a nested struct. It is boxed, so a struct may contain itself.
#[doc(hidden)]
pub type Nested<'a, T> = Pin<Box<dyn Future<Output = Option<T>> + Send + 'a>>;

/// A struct with `#[derive(Validate)]`.
#[doc(hidden)]
pub trait ViaValidate<T> {
    /// Read the value.
    fn read<'a>(self, value: &'a Value, cx: &'a mut Context) -> Nested<'a, T>;

    /// The JSON of the value, from the JSON it was read from.
    fn write(self, value: &T, raw: Option<&Value>) -> Value;

    /// Tell if the value alone stands for a list of one.
    fn alone(self, _value: &Value) -> bool
    where
        Self: Sized,
    {
        false
    }
}

impl<T: Validate> ViaValidate<T> for &&&&Leaf<T> {
    fn read<'a>(self, value: &'a Value, cx: &'a mut Context) -> Nested<'a, T> {
        Box::pin(T::__validate_at(value, cx))
    }

    fn write(self, value: &T, raw: Option<&Value>) -> Value {
        value.__to_value(raw.unwrap_or(&Value::Null))
    }
}

/// A type that reads itself, as `String` and the numbers.
#[doc(hidden)]
pub trait ViaInput<T> {
    /// Read the value.
    fn read(self, value: &Value, cx: &mut Context) -> Ready<Option<T>>;

    /// The JSON of the value.
    fn write(self, value: &T, raw: Option<&Value>) -> Value;

    /// Tell if the value alone stands for a list of one.
    fn alone(self, value: &Value) -> bool;
}

impl<T: Input> ViaInput<T> for &&&Leaf<T> {
    fn read(self, value: &Value, cx: &mut Context) -> Ready<Option<T>> {
        ready(T::read(value, cx))
    }

    fn write(self, value: &T, _: Option<&Value>) -> Value {
        value.write()
    }

    fn alone(self, value: &Value) -> bool {
        T::alone(value)
    }
}

/// An enum with `#[derive(Enum)]`.
#[doc(hidden)]
pub trait ViaEnum<T> {
    /// Read the value.
    fn read(self, value: &Value, cx: &mut Context) -> Ready<Option<T>>;

    /// The text of the value.
    fn write(self, value: &T, raw: Option<&Value>) -> Value;

    /// Tell if the value alone stands for a list of one.
    fn alone(self, _value: &Value) -> bool
    where
        Self: Sized,
    {
        false
    }
}

impl<T: Enum + Send> ViaEnum<T> for &&Leaf<T> {
    fn read(self, value: &Value, cx: &mut Context) -> Ready<Option<T>> {
        let found = value.as_str().and_then(|text| {
            T::VALUES
                .iter()
                .copied()
                .find(|choice| choice.as_str() == text)
        });

        if found.is_none() {
            let choices: Vec<&str> = T::VALUES.iter().map(Enum::as_str).collect();

            cx.report("enum", Some(json!({ "choices": choices })));
        }

        ready(found)
    }

    fn write(self, value: &T, _: Option<&Value>) -> Value {
        Value::String(value.as_str().to_string())
    }
}

/// Any other type that serde reads.
#[doc(hidden)]
pub trait ViaSerde<T> {
    /// Read the value.
    fn read(self, value: &Value, cx: &mut Context) -> Ready<Option<T>>;

    /// The JSON it was read from, as serde may not write the type.
    fn write(self, value: &T, raw: Option<&Value>) -> Value;

    /// Tell if the value alone stands for a list of one.
    fn alone(self, _value: &Value) -> bool
    where
        Self: Sized,
    {
        false
    }
}

impl<T: DeserializeOwned> ViaSerde<T> for &Leaf<T> {
    fn read(self, value: &Value, cx: &mut Context) -> Ready<Option<T>> {
        match T::deserialize(value) {
            Ok(found) => ready(Some(found)),
            Err(_) => {
                cx.report("invalid", None);
                ready(None)
            }
        }
    }

    fn write(self, _: &T, raw: Option<&Value>) -> Value {
        raw.cloned().unwrap_or(Value::Null)
    }
}
