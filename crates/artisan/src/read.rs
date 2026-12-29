//! How `#[command]` turns a typed text into the type of a field.
//!
//! The type is only known where the macro writes the code, so the right conversion is
//! chosen by the number of `&` in front of a `Reader`: the first trait that fits wins.

use std::marker::PhantomData;
use std::str::FromStr;

use athenna_common::{Enum, Result};

use crate::ArtisanError;
use crate::spec::{Input, Name, Problem};

/// Chooses how to read a text as `T`.
#[doc(hidden)]
pub struct Reader<T>(PhantomData<T>);

impl<T> Reader<T> {
    /// A reader for `T`.
    #[doc(hidden)]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(PhantomData)
    }
}

/// An enum with `#[derive(Enum)]`: one of its texts.
#[doc(hidden)]
pub trait ReadEnum {
    /// The type that is read.
    type Value;
    /// Read the text.
    fn read(&self, text: &str) -> Result<Self::Value, Problem>;
}

impl<T: Enum + FromStr> ReadEnum for &&&Reader<T> {
    type Value = T;

    fn read(&self, text: &str) -> Result<T, Problem> {
        text.parse()
            .map_err(|_| Problem::Choice(T::values().iter().map(Enum::as_str).collect()))
    }
}

/// A number of Rust.
#[doc(hidden)]
pub trait Number {
    /// `true` for the integers.
    const WHOLE: bool;
}

macro_rules! numbers {
    ($whole:literal: $($type:ty),*) => {
        $(impl Number for $type { const WHOLE: bool = $whole; })*
    };
}

numbers!(true: u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize);
numbers!(false: f32, f64);

/// A number.
#[doc(hidden)]
pub trait ReadNumber {
    /// The type that is read.
    type Value;
    /// Read the text.
    fn read(&self, text: &str) -> Result<Self::Value, Problem>;
}

impl<T: Number + FromStr> ReadNumber for &&Reader<T> {
    type Value = T;

    fn read(&self, text: &str) -> Result<T, Problem> {
        text.parse().map_err(|_| {
            if T::WHOLE {
                Problem::WholeNumber
            } else {
                Problem::Number
            }
        })
    }
}

/// Any type that a text parses into, as `String` and `PathBuf`.
#[doc(hidden)]
pub trait ReadText {
    /// The type that is read.
    type Value;
    /// Read the text.
    fn read(&self, text: &str) -> Result<Self::Value, Problem>;
}

impl<T: FromStr> ReadText for &Reader<T> {
    type Value = T;

    fn read(&self, text: &str) -> Result<T, Problem> {
        text.parse().map_err(|_| Problem::Invalid)
    }
}

/// Any type made from a `String`, as `Secret<String>`.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "an argument or an option cannot be `{Self}`",
    note = "use a text, a number, a `bool`, an enum with `#[derive(Enum)]`, or a type with `FromStr`"
)]
pub trait ReadInto {
    /// The type that is read.
    type Value;
    /// Read the text.
    fn read(&self, text: &str) -> Result<Self::Value, Problem>;
}

impl<T: From<String>> ReadInto for Reader<T> {
    type Value = T;

    fn read(&self, text: &str) -> Result<T, Problem> {
        Ok(T::from(text.to_string()))
    }
}

/// The values that a field accepts: the texts of an enum, or none.
#[doc(hidden)]
pub trait ChoicesOf {
    /// The texts.
    fn choices(&self) -> Vec<&'static str>;
}

impl<T: Enum> ChoicesOf for &Reader<T> {
    fn choices(&self) -> Vec<&'static str> {
        T::values().iter().map(Enum::as_str).collect()
    }
}

impl<T> ChoicesOf for Reader<T> {
    fn choices(&self) -> Vec<&'static str> {
        Vec::new()
    }
}

/// What is wrong with a text, without the text.
#[doc(hidden)]
pub fn problem<T>(text: &str, read: fn(&str) -> Result<T, Problem>) -> Option<Problem> {
    read(text).err()
}

/// One value, or the default.
///
/// # Errors
///
/// Fails when it is missing or cannot be read.
#[doc(hidden)]
pub fn single<T>(
    input: &Input,
    name: Name,
    default: Option<&'static str>,
    read: fn(&str) -> Result<T, Problem>,
) -> Result<T> {
    let text = input
        .texts(name)
        .and_then(|texts| texts.last().map(String::as_str))
        .or(default)
        .ok_or_else(|| invalid(format!("{} is missing", name.describe())))?;

    read(text).map_err(|problem| invalid(problem.message(name)))
}

/// One value that may be missing.
///
/// # Errors
///
/// Fails when it cannot be read.
#[doc(hidden)]
pub fn optional<T>(
    input: &Input,
    name: Name,
    read: fn(&str) -> Result<T, Problem>,
) -> Result<Option<T>> {
    match input.texts(name).and_then(|texts| texts.last()) {
        Some(text) => read(text)
            .map(Some)
            .map_err(|problem| invalid(problem.message(name))),
        None => Ok(None),
    }
}

/// Every value.
///
/// # Errors
///
/// Fails when one cannot be read.
#[doc(hidden)]
pub fn many<T>(input: &Input, name: Name, read: fn(&str) -> Result<T, Problem>) -> Result<Vec<T>> {
    input
        .texts(name)
        .map(|texts| {
            texts
                .iter()
                .map(|text| read(text).map_err(|problem| invalid(problem.message(name))))
                .collect()
        })
        .unwrap_or_else(|| Ok(Vec::new()))
}

/// `true` when the flag was given.
#[doc(hidden)]
pub fn flag(input: &Input, name: Name) -> bool {
    input.texts(name).is_some()
}

/// The value of a field in `Default`.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `Default`, which `#[command]` needs for `Command::default()`",
    note = "for an enum, add `#[derive(Default)]` and `#[default]` on one of its values"
)]
pub trait Blank {
    /// The value.
    fn blank() -> Self;
}

impl<T: Default> Blank for T {
    fn blank() -> Self {
        T::default()
    }
}

/// The value of an argument or an option in `Default`.
#[doc(hidden)]
pub fn blank<T: Blank>() -> T {
    T::blank()
}

/// The value of a field with a default, in `Default`.
#[doc(hidden)]
pub fn blank_or<T: Blank>(default: &str, read: fn(&str) -> Result<T, Problem>) -> T {
    read(default).unwrap_or_else(|_| T::blank())
}

/// A field that is the state of the command: a service, or its `Default`.
#[doc(hidden)]
pub fn state<T: athenna_ioc::__private::Injectable>() -> T {
    athenna_ioc::__private::field::<T>()
}

fn invalid(message: String) -> athenna_common::Exception {
    ArtisanError::InvalidArguments {
        command: None,
        message,
    }
    .into()
}
