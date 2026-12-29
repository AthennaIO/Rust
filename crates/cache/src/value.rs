//! How a value becomes the text that a store keeps, and back.
//!
//! A text is kept as it is and any other value as JSON, so `"1"` is kept as `1` and a
//! struct as `{"id":1}`. A value is read as JSON first and, when it is not of the type
//! asked, as the text it is: a `String` reads `1`, and a `u64` reads it too.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::CacheError;

/// The text that the store keeps for a value.
pub(crate) fn encode<V: Serialize>(key: &str, value: V) -> Result<String, CacheError> {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => Ok(text),
        Ok(value) => Ok(value.to_string()),
        Err(_) => Err(CacheError::Encode { key: key.into() }),
    }
}

/// The value of the text that the store keeps, as the type asked.
pub(crate) fn decode<T: DeserializeOwned>(key: &str, text: String) -> Result<T, CacheError> {
    if let Ok(value) = serde_json::from_str(&text) {
        return Ok(value);
    }

    serde_json::from_value(Value::String(text)).map_err(|_| CacheError::Decode { key: key.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_kept_as_it_is_and_the_rest_as_json() {
        assert_eq!(encode("k", "1").unwrap(), "1");
        assert_eq!(encode("k", "hello").unwrap(), "hello");
        assert_eq!(encode("k", 1).unwrap(), "1");
        assert_eq!(encode("k", true).unwrap(), "true");
        assert_eq!(
            encode("k", serde_json::json!({ "id": 1 })).unwrap(),
            r#"{"id":1}"#
        );
    }

    #[test]
    fn a_value_is_read_as_json_or_as_its_text() {
        assert_eq!(decode::<String>("k", "1".into()).unwrap(), "1");
        assert_eq!(decode::<String>("k", "hello".into()).unwrap(), "hello");
        assert_eq!(
            decode::<String>("k", r#"{"id":1}"#.into()).unwrap(),
            r#"{"id":1}"#
        );
        assert_eq!(decode::<u64>("k", "1".into()).unwrap(), 1);
        assert_eq!(
            decode::<Value>("k", "hello".into()).unwrap(),
            Value::from("hello")
        );
        assert_eq!(
            decode::<u64>("k", "hello".into()),
            Err(CacheError::Decode { key: "k".into() })
        );
    }
}
