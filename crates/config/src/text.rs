//! Converts the text of a variable to the type of its field, with serde.
//!
//! Every type that serde reads works: numbers, `bool`, `String`, `Option`, lists,
//! `Secret`, `Duration`, the enums of `#[derive(Enum)]` and JSON for maps and structs.
//! The errors say only what was expected, never the text, because it may be a secret.

use std::fmt::{self, Display, Formatter};
use std::time::Duration;

use athenna_common::Parser;
use serde::de::value::{MapDeserializer, SeqDeserializer};
use serde::de::{
    self, DeserializeOwned, Deserializer, Expected, IntoDeserializer, Unexpected, Visitor,
};
use serde::forward_to_deserialize_any;

/// How a field reads its text. The macro `#[section]` writes it.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// What separates the items of a list.
    pub separator: &'static str,
    /// The unit of a `Duration` written as a number.
    pub unit: Unit,
}

impl Options {
    pub(crate) const DEFAULT: Self = Self {
        separator: ",",
        unit: Unit::None,
    };
}

/// The unit of a `Duration` written as a number, as `seconds` in `#[env]`.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// The text is a time with its unit, such as `30s` or `15m`.
    None,
    /// The text is a number of seconds.
    Seconds,
    /// The text is a number of minutes.
    Minutes,
    /// The text is a number of milliseconds.
    Millis,
}

impl Unit {
    /// The `Duration` of an amount in this unit. A negative amount is zero.
    #[doc(hidden)]
    pub fn duration(self, amount: f64) -> Duration {
        let seconds = match self {
            Self::None | Self::Seconds => amount,
            Self::Minutes => amount * 60.0,
            Self::Millis => amount / 1000.0,
        };

        Duration::try_from_secs_f64(seconds).unwrap_or(Duration::ZERO)
    }

    fn describe(self) -> &'static str {
        match self {
            Self::None => "an amount of time, such as `30s` or `15m`",
            Self::Seconds => "a number of seconds",
            Self::Minutes => "a number of minutes",
            Self::Millis => "a number of milliseconds",
        }
    }
}

/// What a text should have been. It never has the text itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mismatch(pub(crate) String);

impl Display for Mismatch {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Mismatch {}

impl de::Error for Mismatch {
    /// Other types write their own messages, which may have the text. So they are
    /// replaced.
    fn custom<T: Display>(_message: T) -> Self {
        Self("a valid value".to_string())
    }

    fn invalid_type(_unexpected: Unexpected<'_>, expected: &dyn Expected) -> Self {
        Self(expected.to_string())
    }

    fn invalid_value(_unexpected: Unexpected<'_>, expected: &dyn Expected) -> Self {
        Self(expected.to_string())
    }

    fn invalid_length(_length: usize, expected: &dyn Expected) -> Self {
        Self(expected.to_string())
    }

    fn unknown_variant(_variant: &str, expected: &'static [&'static str]) -> Self {
        Self(format!("one of: {}", list(expected)))
    }

    fn unknown_field(_field: &str, expected: &'static [&'static str]) -> Self {
        Self(format!("an object with only: {}", list(expected)))
    }

    fn missing_field(field: &'static str) -> Self {
        Self(format!("an object with `{field}`"))
    }
}

fn list(names: &[&str]) -> String {
    names
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Convert a text to `T`.
pub(crate) fn parse<T: DeserializeOwned>(text: &str, options: &Options) -> Result<T, Mismatch> {
    T::deserialize(Text { text, options })
}

/// A text that serde reads as any type.
#[derive(Clone, Copy)]
struct Text<'a> {
    text: &'a str,
    options: &'a Options,
}

impl Text<'_> {
    fn number<N: std::str::FromStr>(
        &self,
        describe: impl FnOnce() -> String,
    ) -> Result<N, Mismatch> {
        self.text.trim().parse().map_err(|_| Mismatch(describe()))
    }

    /// Read the text as JSON, for maps, structs and lists written in JSON.
    fn json<'de, V: Visitor<'de>>(&self, visitor: V, expected: &str) -> Result<V::Value, Mismatch> {
        let wrong = |_| Mismatch(expected.to_string());
        let value: serde_json::Value = serde_json::from_str(self.text.trim()).map_err(wrong)?;

        value.deserialize_any(visitor).map_err(wrong)
    }

    fn duration(&self) -> Result<Duration, Mismatch> {
        let unit = self.options.unit;
        let wrong = || Mismatch(unit.describe().to_string());

        match unit {
            Unit::None => Parser::time_to_duration(self.text.trim()).map_err(|_| wrong()),
            _ => {
                let amount: f64 = self.text.trim().parse().map_err(|_| wrong())?;

                match amount.is_finite() && amount >= 0.0 {
                    true => Ok(unit.duration(amount)),
                    false => Err(wrong()),
                }
            }
        }
    }
}

macro_rules! whole_numbers {
    ($($method:ident => $kind:ty, $visit:ident;)*) => {
        $(
            fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
                let number: $kind = self.number(|| {
                    format!("a whole number from {} to {}", <$kind>::MIN, <$kind>::MAX)
                })?;

                visitor.$visit(number)
            }
        )*
    };
}

impl<'de> Deserializer<'de> for Text<'_> {
    type Error = Mismatch;

    /// A type that accepts anything, as `serde_json::Value`, gets JSON when the text is
    /// JSON, and the text otherwise.
    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        match serde_json::from_str::<serde_json::Value>(self.text.trim()) {
            Ok(value) => value
                .deserialize_any(visitor)
                .map_err(|_| Mismatch("a valid value".to_string())),
            Err(_) => visitor.visit_str(self.text),
        }
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        match self.text.trim() {
            "true" => visitor.visit_bool(true),
            "false" => visitor.visit_bool(false),
            _ => Err(Mismatch("`true` or `false`".to_string())),
        }
    }

    whole_numbers! {
        deserialize_i8 => i8, visit_i8;
        deserialize_i16 => i16, visit_i16;
        deserialize_i32 => i32, visit_i32;
        deserialize_i64 => i64, visit_i64;
        deserialize_i128 => i128, visit_i128;
        deserialize_u8 => u8, visit_u8;
        deserialize_u16 => u16, visit_u16;
        deserialize_u32 => u32, visit_u32;
        deserialize_u64 => u64, visit_u64;
        deserialize_u128 => u128, visit_u128;
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        visitor.visit_f32(self.number(|| "a number".to_string())?)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        visitor.visit_f64(self.number(|| "a number".to_string())?)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        let mut letters = self.text.chars();

        match (letters.next(), letters.next()) {
            (Some(letter), None) => visitor.visit_char(letter),
            _ => Err(Mismatch("one character".to_string())),
        }
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        visitor.visit_str(self.text)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        visitor.visit_str(self.text)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        visitor.visit_bytes(self.text.as_bytes())
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        visitor.visit_bytes(self.text.as_bytes())
    }

    /// An empty variable is missing, so a text here is always a value.
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        visitor.visit_some(self)
    }

    fn deserialize_unit<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, Mismatch> {
        Err(Mismatch("empty".to_string()))
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Mismatch> {
        self.deserialize_unit(visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Mismatch> {
        visitor.visit_newtype_struct(self)
    }

    /// A list is written with a separator, as `a,b,c`, or in JSON.
    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        if self.text.trim_start().starts_with('[') {
            return self.json(visitor, "a list in JSON");
        }

        let items = self
            .text
            .split(self.options.separator)
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(|text| Text {
                text,
                options: self.options,
            });

        let mut items = SeqDeserializer::new(items);
        let value = visitor.visit_seq(&mut items)?;

        items.end()?;

        Ok(value)
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        _length: usize,
        visitor: V,
    ) -> Result<V::Value, Mismatch> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _length: usize,
        visitor: V,
    ) -> Result<V::Value, Mismatch> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Mismatch> {
        self.json(visitor, "an object in JSON")
    }

    /// `Duration` is a struct for serde. Here it is written as a time.
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Mismatch> {
        if name == "Duration" && fields == ["secs", "nanos"] {
            let duration = self.duration()?;
            let parts = [
                ("secs", duration.as_secs()),
                ("nanos", u64::from(duration.subsec_nanos())),
            ];

            return visitor.visit_map(MapDeserializer::new(parts.into_iter()));
        }

        self.json(visitor, "an object in JSON")
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Mismatch> {
        visitor.visit_enum(self.text.trim().into_deserializer())
    }

    forward_to_deserialize_any! { identifier ignored_any }
}

impl<'de> IntoDeserializer<'de, Mismatch> for Text<'_> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use athenna_common::Secret;

    use super::{Options, Unit, parse};

    fn read<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
        parse(text, &Options::DEFAULT).map_err(|error| error.0)
    }

    #[test]
    fn converts_the_simple_types() {
        assert_eq!(read::<u16>("3000"), Ok(3000));
        assert_eq!(read::<u16>("01234"), Ok(1234));
        assert_eq!(read::<bool>("true"), Ok(true));
        assert_eq!(read::<f64>("1.5"), Ok(1.5));
        assert_eq!(read::<String>("01234"), Ok("01234".to_string()));
        assert_eq!(read::<Option<String>>("a"), Ok(Some("a".to_string())));
        assert_eq!(
            read::<Secret<String>>("key").map(|key| key.expose().clone()),
            Ok("key".to_string())
        );
    }

    #[test]
    fn says_what_was_expected_without_the_text() {
        assert_eq!(read::<bool>("TRUE"), Err("`true` or `false`".to_string()));
        assert_eq!(
            read::<u16>("70000"),
            Err("a whole number from 0 to 65535".to_string())
        );
        assert_eq!(read::<f64>("abc"), Err("a number".to_string()));
    }

    #[test]
    fn reads_lists_with_a_separator_or_in_json() {
        assert_eq!(read::<Vec<u16>>("1, 2,,3"), Ok(vec![1, 2, 3]));
        assert_eq!(
            read::<Vec<String>>("[\"a\",\"b\"]"),
            Ok(vec!["a".into(), "b".into()])
        );
        assert_eq!(read::<Vec<String>>(" "), Ok(vec![]));

        let options = Options {
            separator: ";",
            unit: Unit::None,
        };

        assert_eq!(
            parse::<Vec<String>>("a,b;c", &options).map_err(|error| error.0),
            Ok(vec!["a,b".to_string(), "c".to_string()])
        );
    }

    #[test]
    fn reads_times_with_and_without_a_unit() {
        assert_eq!(read::<Duration>("15m"), Ok(Duration::from_secs(900)));
        assert_eq!(
            read::<Duration>("15"),
            Ok(Duration::from_millis(15)),
            "a number without a unit is in milliseconds, as in `Parser::time_to_ms()`"
        );

        let seconds = Options {
            separator: ",",
            unit: Unit::Seconds,
        };

        assert_eq!(
            parse::<Duration>("1.5", &seconds).map_err(|error| error.0),
            Ok(Duration::from_millis(1500))
        );
        assert_eq!(
            parse::<Duration>("-1", &seconds).map_err(|error| error.0),
            Err("a number of seconds".to_string())
        );
    }

    #[test]
    fn reads_maps_and_values_in_json() {
        assert_eq!(
            read::<BTreeMap<String, u8>>("{\"a\": 1}"),
            Ok(BTreeMap::from([("a".to_string(), 1)]))
        );
        assert_eq!(
            read::<serde_json::Value>("3000"),
            Ok(serde_json::json!(3000))
        );
        assert_eq!(
            read::<serde_json::Value>("abc"),
            Ok(serde_json::json!("abc"))
        );
        assert_eq!(
            read::<BTreeMap<String, u8>>("{\"a\": 1} extra"),
            Err("an object in JSON".to_string())
        );
    }
}
