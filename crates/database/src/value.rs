use std::fmt;

use serde::Serialize;
use serde::ser::{self, Impossible};

use crate::DatabaseError;
use crate::error::ordinal;

/// A value of a placeholder, as `bind()` keeps it until the database says its type.
///
/// Any value that `serde` writes becomes one: a `Vec<u8>` stays bytes, a `f64` keeps `NaN`,
/// and a struct or a map becomes JSON.
///
/// # Examples
///
/// ```
/// use athenna_database::Value;
///
/// assert_eq!(Value::from_serialize(7)?, Value::Int(7));
/// assert_eq!(Value::from_serialize(vec![1_u8, 2])?, Value::Bytes(vec![1, 2]));
/// assert_eq!(Value::from_serialize(None::<String>)?, Value::Null);
/// # Ok::<(), athenna_database::DatabaseError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Value {
    /// `NULL`.
    Null,
    /// A `bool`.
    Bool(bool),
    /// A whole number.
    Int(i64),
    /// A whole number above `i64::MAX`, or of an unsigned type.
    UInt(u64),
    /// A number with a fraction, `NaN` and the infinities included.
    Float(f64),
    /// A text.
    Text(String),
    /// Bytes, as a `Vec<u8>`.
    Bytes(Vec<u8>),
    /// A list, as a `Vec` or an array.
    List(Vec<Value>),
    /// A JSON object, as a struct or a map.
    Json(serde_json::Value),
}

impl Value {
    /// The value of anything that `serde` writes.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::InvalidValue`] when `serde` fails, as a map whose keys are not
    /// texts.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Value;
    /// use serde_json::json;
    ///
    /// assert_eq!(Value::from_serialize("Ana")?, Value::Text("Ana".into()));
    /// assert_eq!(Value::from_serialize(json!({ "plan": "pro" }))?, Value::Json(json!({ "plan": "pro" })));
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    pub fn from_serialize(value: impl Serialize) -> Result<Self, DatabaseError> {
        value
            .serialize(Serializer)
            .map_err(|_| DatabaseError::InvalidValue {
                position: ordinal(1),
                expected: "value that serde writes".into(),
            })
    }

    /// Whether it is `NULL`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Value;
    ///
    /// assert!(Value::Null.is_null());
    /// ```
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// The value as JSON, `None` for a number that JSON has not, as `NaN`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Value;
    /// use serde_json::json;
    ///
    /// assert_eq!(Value::Bytes(vec![1, 2]).to_json(), Some(json!([1, 2])));
    /// assert_eq!(Value::Float(f64::NAN).to_json(), None);
    /// ```
    pub fn to_json(&self) -> Option<serde_json::Value> {
        let json = match self {
            Self::Null => serde_json::Value::Null,
            Self::Bool(flag) => serde_json::Value::Bool(*flag),
            Self::Int(number) => serde_json::Value::from(*number),
            Self::UInt(number) => serde_json::Value::from(*number),
            Self::Float(number) => {
                serde_json::Value::Number(serde_json::Number::from_f64(*number)?)
            }
            Self::Text(text) => serde_json::Value::String(text.clone()),
            Self::Bytes(bytes) => serde_json::Value::from(bytes.clone()),
            Self::List(items) => {
                serde_json::Value::Array(items.iter().map(Self::to_json).collect::<Option<_>>()?)
            }
            Self::Json(json) => json.clone(),
        };

        Some(json)
    }
}

/// Why `serde` could not write a value.
#[derive(Debug)]
pub(crate) struct Refused(String);

impl fmt::Display for Refused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

impl ser::Error for Refused {
    fn custom<T: fmt::Display>(message: T) -> Self {
        Self(message.to_string())
    }
}

/// Writes a value of `serde` as a [`Value`].
struct Serializer;

/// JSON of any value, for the parts of an object.
fn json(value: &(impl Serialize + ?Sized)) -> Result<serde_json::Value, Refused> {
    serde_json::to_value(value).map_err(|error| Refused(error.to_string()))
}

impl ser::Serializer for Serializer {
    type Ok = Value;
    type Error = Refused;
    type SerializeSeq = List;
    type SerializeTuple = List;
    type SerializeTupleStruct = List;
    type SerializeTupleVariant = Variant<Vec<serde_json::Value>>;
    type SerializeMap = Object;
    type SerializeStruct = Object;
    type SerializeStructVariant = Variant<serde_json::Map<String, serde_json::Value>>;

    fn serialize_bool(self, value: bool) -> Result<Value, Refused> {
        Ok(Value::Bool(value))
    }

    fn serialize_i8(self, value: i8) -> Result<Value, Refused> {
        Ok(Value::Int(value.into()))
    }

    fn serialize_i16(self, value: i16) -> Result<Value, Refused> {
        Ok(Value::Int(value.into()))
    }

    fn serialize_i32(self, value: i32) -> Result<Value, Refused> {
        Ok(Value::Int(value.into()))
    }

    fn serialize_i64(self, value: i64) -> Result<Value, Refused> {
        Ok(Value::Int(value))
    }

    fn serialize_i128(self, value: i128) -> Result<Value, Refused> {
        Ok(match i64::try_from(value) {
            Ok(value) => Value::Int(value),
            Err(_) => Value::Text(value.to_string()),
        })
    }

    fn serialize_u8(self, value: u8) -> Result<Value, Refused> {
        Ok(Value::Int(value.into()))
    }

    fn serialize_u16(self, value: u16) -> Result<Value, Refused> {
        Ok(Value::Int(value.into()))
    }

    fn serialize_u32(self, value: u32) -> Result<Value, Refused> {
        Ok(Value::Int(value.into()))
    }

    fn serialize_u64(self, value: u64) -> Result<Value, Refused> {
        Ok(match i64::try_from(value) {
            Ok(value) => Value::Int(value),
            Err(_) => Value::UInt(value),
        })
    }

    fn serialize_u128(self, value: u128) -> Result<Value, Refused> {
        Ok(match i64::try_from(value) {
            Ok(value) => Value::Int(value),
            Err(_) => Value::Text(value.to_string()),
        })
    }

    fn serialize_f32(self, value: f32) -> Result<Value, Refused> {
        Ok(Value::Float(value.into()))
    }

    fn serialize_f64(self, value: f64) -> Result<Value, Refused> {
        Ok(Value::Float(value))
    }

    fn serialize_char(self, value: char) -> Result<Value, Refused> {
        Ok(Value::Text(value.to_string()))
    }

    fn serialize_str(self, value: &str) -> Result<Value, Refused> {
        Ok(Value::Text(value.into()))
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<Value, Refused> {
        Ok(Value::Bytes(value.into()))
    }

    fn serialize_none(self) -> Result<Value, Refused> {
        Ok(Value::Null)
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<Value, Refused> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<Value, Refused> {
        Ok(Value::Null)
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<Value, Refused> {
        Ok(Value::Null)
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<Value, Refused> {
        Ok(Value::Text(variant.into()))
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<Value, Refused> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Value, Refused> {
        let mut object = serde_json::Map::new();

        object.insert(variant.into(), json(value)?);
        Ok(Value::Json(serde_json::Value::Object(object)))
    }

    fn serialize_seq(self, length: Option<usize>) -> Result<List, Refused> {
        Ok(List::new(length.unwrap_or_default()))
    }

    fn serialize_tuple(self, length: usize) -> Result<List, Refused> {
        Ok(List::new(length))
    }

    fn serialize_tuple_struct(self, _name: &'static str, length: usize) -> Result<List, Refused> {
        Ok(List::new(length))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        length: usize,
    ) -> Result<Variant<Vec<serde_json::Value>>, Refused> {
        Ok(Variant {
            name: variant,
            content: Vec::with_capacity(length),
        })
    }

    fn serialize_map(self, _length: Option<usize>) -> Result<Object, Refused> {
        Ok(Object::default())
    }

    fn serialize_struct(self, _name: &'static str, _length: usize) -> Result<Object, Refused> {
        Ok(Object::default())
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        _length: usize,
    ) -> Result<Variant<serde_json::Map<String, serde_json::Value>>, Refused> {
        Ok(Variant {
            name: variant,
            content: serde_json::Map::new(),
        })
    }
}

/// The items of a list. While every item is a `u8`, they stay bytes, so a `Vec<u8>` of
/// megabytes takes megabytes.
pub(crate) enum List {
    Bytes(Vec<u8>),
    Items(Vec<Value>),
}

impl List {
    fn new(length: usize) -> Self {
        Self::Bytes(Vec::with_capacity(length.min(1 << 20)))
    }

    fn push<T: ?Sized + Serialize>(&mut self, item: &T) -> Result<(), Refused> {
        if let Self::Bytes(bytes) = self {
            match item.serialize(Byte) {
                Ok(byte) => {
                    bytes.push(byte);
                    return Ok(());
                }
                Err(_) => {
                    let items = bytes
                        .drain(..)
                        .map(|byte| Value::Int(byte.into()))
                        .collect();

                    *self = Self::Items(items);
                }
            }
        }

        if let Self::Items(items) = self {
            items.push(item.serialize(Serializer)?);
        }

        Ok(())
    }

    fn finish(self) -> Value {
        match self {
            // An empty list is a list, not empty bytes.
            Self::Bytes(bytes) if bytes.is_empty() => Value::List(Vec::new()),
            Self::Bytes(bytes) => Value::Bytes(bytes),
            Self::Items(items) => Value::List(items),
        }
    }
}

impl ser::SerializeSeq for List {
    type Ok = Value;
    type Error = Refused;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, item: &T) -> Result<(), Refused> {
        self.push(item)
    }

    fn end(self) -> Result<Value, Refused> {
        Ok(self.finish())
    }
}

impl ser::SerializeTuple for List {
    type Ok = Value;
    type Error = Refused;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, item: &T) -> Result<(), Refused> {
        self.push(item)
    }

    fn end(self) -> Result<Value, Refused> {
        Ok(self.finish())
    }
}

impl ser::SerializeTupleStruct for List {
    type Ok = Value;
    type Error = Refused;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, item: &T) -> Result<(), Refused> {
        self.push(item)
    }

    fn end(self) -> Result<Value, Refused> {
        Ok(self.finish())
    }
}

/// The fields of a struct or a map, as a JSON object.
#[derive(Default)]
pub(crate) struct Object {
    fields: serde_json::Map<String, serde_json::Value>,
    key: Option<String>,
}

impl ser::SerializeMap for Object {
    type Ok = Value;
    type Error = Refused;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Refused> {
        self.key = Some(match json(key)? {
            serde_json::Value::String(key) => key,
            serde_json::Value::Number(key) => key.to_string(),
            serde_json::Value::Bool(key) => key.to_string(),
            _ => return Err(Refused("a key of a map is a text".into())),
        });
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Refused> {
        let key = self.key.take().unwrap_or_default();

        self.fields.insert(key, json(value)?);
        Ok(())
    }

    fn end(self) -> Result<Value, Refused> {
        Ok(Value::Json(serde_json::Value::Object(self.fields)))
    }
}

impl ser::SerializeStruct for Object {
    type Ok = Value;
    type Error = Refused;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Refused> {
        self.fields.insert(key.into(), json(value)?);
        Ok(())
    }

    fn end(self) -> Result<Value, Refused> {
        Ok(Value::Json(serde_json::Value::Object(self.fields)))
    }
}

/// A variant of an enum with fields, as `{ "Variant": .. }`, the form of `serde_json`.
pub(crate) struct Variant<C> {
    name: &'static str,
    content: C,
}

impl ser::SerializeTupleVariant for Variant<Vec<serde_json::Value>> {
    type Ok = Value;
    type Error = Refused;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Refused> {
        self.content.push(json(value)?);
        Ok(())
    }

    fn end(self) -> Result<Value, Refused> {
        let mut object = serde_json::Map::new();

        object.insert(self.name.into(), serde_json::Value::Array(self.content));
        Ok(Value::Json(serde_json::Value::Object(object)))
    }
}

impl ser::SerializeStructVariant for Variant<serde_json::Map<String, serde_json::Value>> {
    type Ok = Value;
    type Error = Refused;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Refused> {
        self.content.insert(key.into(), json(value)?);
        Ok(())
    }

    fn end(self) -> Result<Value, Refused> {
        let mut object = serde_json::Map::new();

        object.insert(self.name.into(), serde_json::Value::Object(self.content));
        Ok(Value::Json(serde_json::Value::Object(object)))
    }
}

/// Accepts only a `u8`, so a list knows whether it is still bytes.
struct Byte;

impl ser::Serializer for Byte {
    type Ok = u8;
    type Error = Refused;
    type SerializeSeq = Impossible<u8, Refused>;
    type SerializeTuple = Impossible<u8, Refused>;
    type SerializeTupleStruct = Impossible<u8, Refused>;
    type SerializeTupleVariant = Impossible<u8, Refused>;
    type SerializeMap = Impossible<u8, Refused>;
    type SerializeStruct = Impossible<u8, Refused>;
    type SerializeStructVariant = Impossible<u8, Refused>;

    fn serialize_u8(self, value: u8) -> Result<u8, Refused> {
        Ok(value)
    }

    fn serialize_bool(self, _: bool) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_i8(self, _: i8) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_i16(self, _: i16) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_i32(self, _: i32) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_i64(self, _: i64) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_u16(self, _: u16) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_u32(self, _: u32) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_u64(self, _: u64) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_f32(self, _: f32) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_f64(self, _: f64) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_char(self, _: char) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_str(self, _: &str) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_bytes(self, _: &[u8]) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_none(self) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_unit(self) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_unit_struct(self, _: &'static str) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: &T,
    ) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<u8, Refused> {
        Err(not_a_byte())
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, Refused> {
        Err(not_a_byte())
    }

    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, Refused> {
        Err(not_a_byte())
    }

    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, Refused> {
        Err(not_a_byte())
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, Refused> {
        Err(not_a_byte())
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, Refused> {
        Err(not_a_byte())
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeStruct, Refused> {
        Err(not_a_byte())
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, Refused> {
        Err(not_a_byte())
    }
}

fn not_a_byte() -> Refused {
    Refused("not a byte".into())
}

/// The columns of a row and their values, in the order of their names.
pub(crate) type Row = std::collections::BTreeMap<String, Value>;

/// The rows of a write, as `serde` writes them.
pub(crate) enum Rows {
    /// A struct or a map.
    One(Row),
    /// A list of structs or maps.
    Many(Vec<Row>),
    /// Anything else, as a number or a list of numbers.
    Other,
}

impl Rows {
    /// The rows of a value: each field becomes a [`Value`] of its own, so a `Vec<u8>` stays
    /// bytes and a `NaN` stays a number, which a trip through JSON would lose.
    pub(crate) fn of(value: impl Serialize) -> Result<Self, DatabaseError> {
        value
            .serialize(RowSerializer)
            .map_err(|_| DatabaseError::InvalidValue {
                position: ordinal(1),
                expected: "value that serde writes".into(),
            })
    }
}

/// Writes a struct, a map, or a list of them, as [`Rows`].
struct RowSerializer;

/// The scalars of `serde`, which are no row.
macro_rules! no_row {
    ($($method:ident($type:ty)),* $(,)?) => {
        $(
            fn $method(self, _value: $type) -> Result<Rows, Refused> {
                Ok(Rows::Other)
            }
        )*
    };
}

impl ser::Serializer for RowSerializer {
    type Ok = Rows;
    type Error = Refused;
    type SerializeSeq = RowList;
    type SerializeTuple = RowList;
    type SerializeTupleStruct = Impossible<Rows, Refused>;
    type SerializeTupleVariant = Impossible<Rows, Refused>;
    type SerializeMap = RowFields;
    type SerializeStruct = RowFields;
    type SerializeStructVariant = Impossible<Rows, Refused>;

    no_row!(
        serialize_bool(bool),
        serialize_i8(i8),
        serialize_i16(i16),
        serialize_i32(i32),
        serialize_i64(i64),
        serialize_i128(i128),
        serialize_u8(u8),
        serialize_u16(u16),
        serialize_u32(u32),
        serialize_u64(u64),
        serialize_u128(u128),
        serialize_f32(f32),
        serialize_f64(f64),
        serialize_char(char),
        serialize_str(&str),
        serialize_bytes(&[u8]),
        serialize_unit_struct(&'static str),
    );

    fn serialize_none(self) -> Result<Rows, Refused> {
        Ok(Rows::Other)
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<Rows, Refused> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<Rows, Refused> {
        Ok(Rows::Other)
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
    ) -> Result<Rows, Refused> {
        Ok(Rows::Other)
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<Rows, Refused> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<Rows, Refused> {
        Ok(Rows::Other)
    }

    fn serialize_seq(self, length: Option<usize>) -> Result<RowList, Refused> {
        Ok(RowList {
            rows: Some(Vec::with_capacity(length.unwrap_or_default().min(1 << 16))),
        })
    }

    fn serialize_tuple(self, length: usize) -> Result<RowList, Refused> {
        self.serialize_seq(Some(length))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _length: usize,
    ) -> Result<Impossible<Rows, Refused>, Refused> {
        Err(Refused("a tuple struct is not a row".into()))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
        _length: usize,
    ) -> Result<Impossible<Rows, Refused>, Refused> {
        Err(Refused("a variant is not a row".into()))
    }

    fn serialize_map(self, _length: Option<usize>) -> Result<RowFields, Refused> {
        Ok(RowFields::default())
    }

    fn serialize_struct(self, _name: &'static str, _length: usize) -> Result<RowFields, Refused> {
        Ok(RowFields::default())
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
        _length: usize,
    ) -> Result<Impossible<Rows, Refused>, Refused> {
        Err(Refused("a variant is not a row".into()))
    }
}

/// The rows of a list; `None` once an item is no row.
struct RowList {
    rows: Option<Vec<Row>>,
}

impl RowList {
    fn push<T: ?Sized + Serialize>(&mut self, item: &T) -> Result<(), Refused> {
        match item.serialize(RowSerializer)? {
            Rows::One(row) => {
                if let Some(rows) = &mut self.rows {
                    rows.push(row);
                }
            }
            Rows::Many(_) | Rows::Other => self.rows = None,
        }

        Ok(())
    }

    fn finish(self) -> Rows {
        self.rows.map_or(Rows::Other, Rows::Many)
    }
}

impl ser::SerializeSeq for RowList {
    type Ok = Rows;
    type Error = Refused;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, item: &T) -> Result<(), Refused> {
        self.push(item)
    }

    fn end(self) -> Result<Rows, Refused> {
        Ok(self.finish())
    }
}

impl ser::SerializeTuple for RowList {
    type Ok = Rows;
    type Error = Refused;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, item: &T) -> Result<(), Refused> {
        self.push(item)
    }

    fn end(self) -> Result<Rows, Refused> {
        Ok(self.finish())
    }
}

/// The columns of a row, each value written by [`Serializer`].
#[derive(Default)]
struct RowFields {
    fields: Row,
    key: Option<String>,
}

impl ser::SerializeMap for RowFields {
    type Ok = Rows;
    type Error = Refused;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Refused> {
        self.key = Some(match json(key)? {
            serde_json::Value::String(key) => key,
            serde_json::Value::Number(key) => key.to_string(),
            serde_json::Value::Bool(key) => key.to_string(),
            _ => return Err(Refused("a key of a map is a text".into())),
        });
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Refused> {
        let key = self.key.take().unwrap_or_default();

        self.fields.insert(key, value.serialize(Serializer)?);
        Ok(())
    }

    fn end(self) -> Result<Rows, Refused> {
        Ok(Rows::One(self.fields))
    }
}

impl ser::SerializeStruct for RowFields {
    type Ok = Rows;
    type Error = Refused;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Refused> {
        self.fields.insert(key.into(), value.serialize(Serializer)?);
        Ok(())
    }

    fn end(self) -> Result<Rows, Refused> {
        Ok(Rows::One(self.fields))
    }
}

#[cfg(test)]
mod tests {
    use serde::Serialize;
    use serde_json::json;

    use super::*;

    #[derive(Serialize)]
    struct Meta {
        plan: &'static str,
        seats: u8,
    }

    #[derive(Serialize)]
    enum Role {
        Admin,
    }

    fn value(value: impl Serialize) -> Value {
        Value::from_serialize(value).unwrap_or(Value::Text("refused".into()))
    }

    #[test]
    fn each_value_keeps_its_kind() {
        assert_eq!(value(true), Value::Bool(true));
        assert_eq!(value(-7_i32), Value::Int(-7));
        assert_eq!(value(u64::MAX), Value::UInt(u64::MAX));
        assert!(matches!(value(f64::NAN), Value::Float(number) if number.is_nan()));
        assert_eq!(value("Ana"), Value::Text("Ana".into()));
        assert_eq!(value(Role::Admin), Value::Text("Admin".into()));
        assert_eq!(value(Some(1)), Value::Int(1));
        assert_eq!(value(()), Value::Null);
        assert_eq!(
            value(["a", "b"]),
            Value::List(vec![Value::Text("a".into()), Value::Text("b".into())])
        );
        assert_eq!(value(Vec::<String>::new()), Value::List(Vec::new()));
        assert_eq!(
            value(Meta {
                plan: "pro",
                seats: 3
            }),
            Value::Json(json!({ "plan": "pro", "seats": 3 }))
        );
        assert_eq!(
            value(json!([1, "a"])),
            Value::List(vec![Value::Int(1), Value::Text("a".into())])
        );
    }

    #[test]
    fn bytes_stay_bytes_until_an_item_is_not_one() {
        assert_eq!(
            value(vec![0_u8; 5_000_000]),
            Value::Bytes(vec![0; 5_000_000])
        );
        assert_eq!(
            value([1_u16, 2]),
            Value::List(vec![Value::Int(1), Value::Int(2)])
        );
        assert_eq!(
            value(json!([1, 300])),
            Value::List(vec![Value::Int(1), Value::Int(300)])
        );
    }
}
