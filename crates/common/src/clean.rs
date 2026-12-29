use serde_json::{Map, Value};

/// Remove what has no value from lists and objects.
///
/// `0` and `false` are values, so they stay.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let user = json!({ "name": "Ana", "email": null, "age": 0, "tags": [] });
///
/// assert_eq!(Clean::clean_object(&user), json!({ "name": "Ana", "age": 0, "tags": [] }));
/// assert_eq!(Clean::deep_clean_object(&user), json!({ "name": "Ana", "age": 0 }));
/// ```
pub struct Clean;

impl Clean {
    /// Remove `null` and `""` from a list. What is inside other lists and objects stays.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let values = [json!(1), json!(null), json!(""), json!(false), json!({})];
    ///
    /// assert_eq!(Clean::clean_array(&values), [json!(1), json!(false), json!({})]);
    /// ```
    pub fn clean_array(values: &[Value]) -> Vec<Value> {
        clean_list(values, false)
    }

    /// Remove the keys that are `null` or `""` from an object. What is inside other lists
    /// and objects stays.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = json!({ "name": "Ana", "nickname": "" });
    ///
    /// assert_eq!(Clean::clean_object(&user), json!({ "name": "Ana" }));
    /// ```
    pub fn clean_object(object: &Value) -> Value {
        clean_value(object, false)
    }

    /// Remove `null`, texts with only spaces, and empty lists and objects, also inside
    /// each other.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let values = [json!(["hey", null]), json!({ "name": null }), json!(" ")];
    ///
    /// assert_eq!(Clean::deep_clean_array(&values), [json!(["hey"])]);
    /// ```
    pub fn deep_clean_array(values: &[Value]) -> Vec<Value> {
        clean_list(values, true)
    }

    /// Remove the keys that are `null`, texts with only spaces, or empty lists and
    /// objects, also inside each other.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let filters = json!({ "page": 0, "search": "", "tags": [null], "sort": {} });
    ///
    /// assert_eq!(Clean::deep_clean_object(&filters), json!({ "page": 0 }));
    /// ```
    pub fn deep_clean_object(object: &Value) -> Value {
        clean_value(object, true)
    }
}

fn clean_list(values: &[Value], deep: bool) -> Vec<Value> {
    values
        .iter()
        .map(|value| {
            if deep {
                clean_value(value, deep)
            } else {
                value.clone()
            }
        })
        .filter(|value| !has_nothing(value, deep))
        .collect()
}

fn clean_value(value: &Value, deep: bool) -> Value {
    match value {
        Value::Array(list) if deep => Value::Array(clean_list(list, deep)),
        Value::Object(map) => {
            let cleaned: Map<String, Value> = map
                .iter()
                .map(|(key, value)| {
                    let value = match value {
                        Value::Object(_) | Value::Array(_) if deep => clean_value(value, deep),
                        _ => value.clone(),
                    };

                    (key.clone(), value)
                })
                .filter(|(_, value)| !has_nothing(value, deep))
                .collect();

            Value::Object(cleaned)
        }
        _ => value.clone(),
    }
}

fn has_nothing(value: &Value, deep: bool) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) if deep => text.trim().is_empty(),
        Value::String(text) => text.is_empty(),
        Value::Array(list) => deep && list.is_empty(),
        Value::Object(map) => deep && map.is_empty(),
        Value::Bool(_) | Value::Number(_) => false,
    }
}
