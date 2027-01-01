//! The JSON of an answer, written at once.
//!
//! The body of an answer is the text of a [`Value`](serde_json::Value), which an interceptor
//! or a log may read. Most requests have neither, so the text is written without making the
//! value first. What would be another text than the one of the value is left to it: a key
//! that repeats, as `#[serde(flatten)]` may write, and a number that the value does not keep.

use std::io::{Error, ErrorKind, Result, Write};

use serde::Serialize;
use serde_json::Serializer;
use serde_json::ser::{CharEscape, CompactFormatter, Formatter};
use smallvec::SmallVec;

/// An object with more keys than this is left to the value, which finds the repeated ones
/// with a map.
const MAX_KEYS: usize = 32;

/// The JSON of a value, or `None` when only a [`Value`](serde_json::Value) may tell it, or
/// its error.
pub(crate) fn write(data: &impl Serialize) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(128);

    // A value is already what `Exact` checks for.
    if is_value(data) {
        return serde_json::to_writer(&mut bytes, data).ok().map(|()| bytes);
    }

    let mut serializer = Serializer::with_formatter(&mut bytes, Exact::default());

    data.serialize(&mut serializer).ok()?;

    Some(bytes)
}

/// Tell if the data is a [`Value`](serde_json::Value), as the one of `json!`. Another type
/// with its name is written in the same way, as serde_json writes it.
fn is_value<T>(_: &T) -> bool {
    std::any::type_name::<T>() == "serde_json::value::Value"
}

/// Writes as the formatter of serde_json, and stops at what a value would write in another
/// way.
#[derive(Default)]
struct Exact {
    /// The hashes of the keys of the open objects, one after the other.
    keys: SmallVec<[u64; 16]>,
    /// Where the keys of each open object begin.
    objects: SmallVec<[usize; 8]>,
    /// The hash of the key that is being written.
    key: Option<u64>,
}

fn unlike<T>() -> Result<T> {
    Err(Error::from(ErrorKind::InvalidData))
}

/// The start and the step of FNV-1a, which is fast for a text as short as a key.
const FNV: (u64, u64) = (0xcbf2_9ce4_8422_2325, 0x0100_0000_01b3);

impl Formatter for Exact {
    fn begin_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> Result<()> {
        self.objects.push(self.keys.len());
        CompactFormatter.begin_object(writer)
    }

    fn end_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> Result<()> {
        if let Some(start) = self.objects.pop() {
            self.keys.truncate(start);
        }

        CompactFormatter.end_object(writer)
    }

    fn begin_object_key<W: ?Sized + Write>(&mut self, writer: &mut W, first: bool) -> Result<()> {
        self.key = Some(FNV.0);
        CompactFormatter.begin_object_key(writer, first)
    }

    fn end_object_key<W: ?Sized + Write>(&mut self, _: &mut W) -> Result<()> {
        let (Some(key), Some(start)) = (self.key.take(), self.objects.last()) else {
            return unlike();
        };
        let keys = &self.keys[*start..];

        // Two keys with the same hash are only a reason to ask the value.
        if keys.len() == MAX_KEYS || keys.contains(&key) {
            return unlike();
        }

        self.keys.push(key);

        Ok(())
    }

    fn write_string_fragment<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> Result<()> {
        if let Some(key) = &mut self.key {
            for byte in fragment.bytes() {
                *key = (*key ^ u64::from(byte)).wrapping_mul(FNV.1);
            }
        }

        writer.write_all(fragment.as_bytes())
    }

    fn write_char_escape<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        escape: CharEscape,
    ) -> Result<()> {
        if self.key.is_some() {
            return unlike();
        }

        CompactFormatter.write_char_escape(writer, escape)
    }

    fn write_f32<W: ?Sized + Write>(&mut self, writer: &mut W, value: f32) -> Result<()> {
        if self.key.is_some() {
            return unlike();
        }

        // A value has no number of 32 bits.
        CompactFormatter.write_f64(writer, f64::from(value))
    }

    fn write_i128<W: ?Sized + Write>(&mut self, _: &mut W, _: i128) -> Result<()> {
        unlike()
    }

    fn write_u128<W: ?Sized + Write>(&mut self, _: &mut W, _: u128) -> Result<()> {
        unlike()
    }

    fn write_raw_fragment<W: ?Sized + Write>(&mut self, _: &mut W, _: &str) -> Result<()> {
        unlike()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use serde::{Serialize, Serializer};
    use serde_json::json;

    use super::write;

    #[derive(Serialize)]
    struct Price {
        small: f32,
        big: f64,
        none: Option<u8>,
        nothing: f64,
        bytes: Vec<u8>,
        kind: Kind,
        other: Kind,
    }

    #[derive(Serialize)]
    enum Kind {
        Unit,
        Named { id: i64 },
    }

    #[derive(Serialize)]
    struct Flat {
        id: u8,
        #[serde(flatten)]
        rest: BTreeMap<String, u8>,
    }

    /// The text is the one of the value, when it is written at once.
    fn same(data: &impl Serialize) -> bool {
        let value = serde_json::to_value(data).unwrap().to_string();

        match write(data) {
            Some(bytes) => {
                assert_eq!(String::from_utf8(bytes).unwrap(), value);
                true
            }
            None => false,
        }
    }

    #[test]
    fn the_text_is_the_one_of_the_value() {
        assert!(same(&Price {
            small: 0.1,
            big: 0.1 + 0.2,
            none: None,
            nothing: f64::NAN,
            bytes: vec![1, 2],
            kind: Kind::Unit,
            other: Kind::Named { id: -7 },
        }));
        assert!(same(&json!({
            "a": { "a": 1, "b": { "a": [{ "a": "\"\n\u{1}é" }, { "a": 1e300 }] } },
            "b": {},
            "c": [],
        })));
        assert!(same(&"text"));
        assert!(same(&()));
        assert!(same(&f64::INFINITY));
        assert!(same(&HashMap::from([(7, true)])));
        assert!(same(&u64::MAX));
    }

    #[test]
    fn what_a_value_writes_in_another_way_is_left_to_it() {
        let rest = BTreeMap::from([("id".to_string(), 2), ("name".to_string(), 3)]);

        assert!(!same(&Flat { id: 1, rest }));
        assert!(!same(&HashMap::from([("a\n", 1)])));
        assert!(!same(&7_u128));
        assert!(write(&u128::MAX).is_none());

        let many: BTreeMap<String, u8> = (0..40).map(|each| (each.to_string(), each)).collect();

        assert!(!same(&many));
        // A value already has each key once.
        assert!(same(&json!(many)));
    }

    #[test]
    fn an_error_is_left_to_the_value() {
        struct Broken;

        impl Serialize for Broken {
            fn serialize<S: Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                Err(serde::ser::Error::custom("broken"))
            }
        }

        assert!(write(&json!([1])).is_some());
        assert!(write(&Broken).is_none());
    }
}
