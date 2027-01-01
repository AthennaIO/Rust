mod builder;
pub(crate) mod compare;
mod path;

use std::collections::HashMap;

pub use builder::ObjectBuilder;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// Read and change JSON values.
///
/// The paths, such as `user.name` or `users[0].name`, work in every method that receives
/// a key. Numbers are compared by their value, so `20` and `20.0` are the same.
///
/// To copy a value, use `.clone()`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let user = json!({ "name": "Ana", "password": "secret" });
///
/// assert_eq!(Json::omit(&user, &["password"]), json!({ "name": "Ana" }));
/// assert_eq!(Json::get(&user, "name"), Some(&json!("Ana")));
/// ```
pub struct Json;

impl Json {
    /// Start an [`ObjectBuilder`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let mut user = Json::builder();
    ///
    /// user.set("name", "Ana");
    ///
    /// assert_eq!(user.object(), &json!({ "name": "Ana" }));
    /// ```
    pub fn builder() -> ObjectBuilder {
        ObjectBuilder::new()
    }

    /// Change every key to `camelCase`, inside objects and lists too.
    ///
    /// When two keys become the same, the last one wins.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = json!({ "first_name": "Ana", "cars": [{ "car_name": "BMW" }] });
    ///
    /// assert_eq!(
    ///     Json::to_camel_case(&user),
    ///     json!({ "firstName": "Ana", "cars": [{ "carName": "BMW" }] })
    /// );
    /// ```
    pub fn to_camel_case(value: &Value) -> Value {
        rename_keys(value, &crate::words::lodash::camel)
    }

    /// Change every key to `snake_case`, inside objects and lists too.
    ///
    /// When two keys become the same, the last one wins.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = json!({ "firstName": "Ana" });
    ///
    /// assert_eq!(Json::to_snake_case(&user), json!({ "first_name": "Ana" }));
    /// ```
    pub fn to_snake_case(value: &Value) -> Value {
        rename_keys(value, &crate::words::lodash::snake)
    }

    /// A copy without some keys. The keys can be paths, such as `users[0].password`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let response = json!({ "data": [1, 2], "meta": { "total": 2 } });
    ///
    /// assert_eq!(Json::omit(&response, &["data"]), json!({ "meta": { "total": 2 } }));
    /// ```
    pub fn omit(value: &Value, keys: &[&str]) -> Value {
        path::omit(value, keys)
    }

    /// A copy with only some keys, in the same places. The keys can be paths.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let response = json!({ "users": [{ "name": "Ana", "age": 22 }] });
    ///
    /// assert_eq!(Json::pick(&response, &["users[0].name"]), json!({ "users": [{ "name": "Ana" }] }));
    /// ```
    pub fn pick(value: &Value, keys: &[&str]) -> Value {
        path::pick(value, keys)
    }

    /// Find every JSON object written inside a text, such as an answer of an AI.
    ///
    /// Only valid objects are returned, with what is inside of them.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let text = r#"The answer is {"name":"Ana"} and also {"age":22}"#;
    ///
    /// assert_eq!(Json::get_json(text), [r#"{"name":"Ana"}"#, r#"{"age":22}"#]);
    /// ```
    pub fn get_json(text: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut ends = HashMap::new();
        let mut start = 0;

        while let Some(position) = text[start..].find('{') {
            let begin = start + position;

            if !ends.contains_key(&begin) {
                find_object_ends(text.as_bytes(), begin, &mut ends);
            }

            // Only a `{` that is closed is read, so a text full of `{` stays fast.
            if let Some(Some(end)) = ends.get(&begin).copied() {
                let object = &text[begin..end];

                if serde_json::from_str::<Map<String, Value>>(object).is_ok() {
                    found.push(object.to_string());
                    start = end;

                    continue;
                }
            }

            start = begin + 1;
        }

        found
    }

    /// Read a JSON text. It is `None` when the text is not valid.
    ///
    /// It can read to any type that implements `Deserialize`, or to a [`Value`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user: Option<Value> = Json::parse(r#"{"name":"Ana"}"#);
    ///
    /// assert_eq!(user, Some(json!({ "name": "Ana" })));
    /// assert_eq!(Json::parse::<Value>("not a JSON"), None);
    /// ```
    pub fn parse<T: DeserializeOwned>(text: &str) -> Option<T> {
        serde_json::from_str(text).ok()
    }

    /// Keep only the keys of the list, and only the ones that are not `null`.
    ///
    /// Use it to accept only some fields of a request. `0`, `false` and `""` are kept.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let body = json!({ "name": "Ana", "active": false, "is_admin": true });
    ///
    /// assert_eq!(
    ///     Json::fillable(&body, &["name", "active", "email"]),
    ///     json!({ "name": "Ana", "active": false })
    /// );
    /// ```
    pub fn fillable(data: &Value, keys: &[&str]) -> Value {
        let mut filled = Map::new();

        for key in keys {
            if let Some(value) = data.get(*key).filter(|value| !value.is_null()) {
                filled.insert((*key).to_string(), value.clone());
            }
        }

        Value::Object(filled)
    }

    /// Find a value by its path. An empty path is the value itself.
    ///
    /// A `null` that exists is `Some(&Value::Null)`. For a default, write
    /// `Json::get(&value, "path").unwrap_or(&default)`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = json!({ "cars": [{ "name": "BMW" }] });
    ///
    /// assert_eq!(Json::get(&user, "cars[0].name"), Some(&json!("BMW")));
    /// assert_eq!(Json::get(&user, "cars.0.name"), Some(&json!("BMW")));
    /// assert_eq!(Json::get(&user, "cars[1].name"), None);
    /// ```
    pub fn get<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
        path::get(value, path)
    }

    /// Write a value by its path, creating the objects and lists in the way.
    ///
    /// A number in the path creates a list. A number more than 1,000 positions after the
    /// end of a list is ignored, because a path from a request could use all the memory.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let mut user = json!({});
    ///
    /// Json::set(&mut user, "cars[0].name", "BMW");
    ///
    /// assert_eq!(user, json!({ "cars": [{ "name": "BMW" }] }));
    /// ```
    pub fn set(value: &mut Value, path: &str, new: impl Into<Value>) {
        path::set(value, path, new.into());
    }

    /// Put the keys of every object in alphabetical order, inside objects and lists too.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let sorted = Json::sort(&json!({ "c": 1, "a": 2 }));
    ///
    /// assert_eq!(sorted.as_object().unwrap().keys().collect::<Vec<_>>(), ["a", "c"]);
    /// ```
    pub fn sort(value: &Value) -> Value {
        match value {
            Value::Array(list) => Value::Array(list.iter().map(Self::sort).collect()),
            Value::Object(map) => {
                let mut keys: Vec<_> = map.keys().collect();

                keys.sort();

                Value::Object(
                    keys.into_iter()
                        .map(|key| (key.clone(), Self::sort(&map[key])))
                        .collect(),
                )
            }
            _ => value.clone(),
        }
    }

    /// Check if two values are the same. Numbers are compared by their value, and the
    /// order of the keys does not matter.
    ///
    /// The `==` of [`Value`] says that `20` and `20.0` are different.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Json::is_equal(&json!({ "age": 20 }), &json!({ "age": 20.0 })));
    /// assert!(!Json::is_equal(&json!([1, 2]), &json!([2, 1])));
    /// ```
    pub fn is_equal(first: &Value, second: &Value) -> bool {
        compare::same(first, second)
    }

    /// What changed from `original` to `current`.
    ///
    /// Objects are compared key by key, inside each other too. A key that was removed is
    /// `null`. Other values, lists included, are returned whole when they changed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let before = json!({ "name": "Ana", "address": { "city": "Curitiba", "zip": "80000" } });
    /// let after = json!({ "name": "Ana", "address": { "city": "Foz", "zip": "80000" } });
    ///
    /// assert_eq!(Json::diff(&before, &after), json!({ "address": { "city": "Foz" } }));
    /// ```
    pub fn diff(original: &Value, current: &Value) -> Value {
        if compare::same(original, current) {
            return Value::Object(Map::new());
        }

        let (Value::Object(original), Value::Object(current)) = (original, current) else {
            return current.clone();
        };
        let mut changes = Map::new();
        let removed = original.keys().filter(|key| !current.contains_key(*key));

        for key in current.keys().chain(removed) {
            let before = original.get(key).unwrap_or(&Value::Null);
            let after = current.get(key).unwrap_or(&Value::Null);

            if compare::same(before, after) {
                continue;
            }

            let change = match (before, after) {
                (Value::Object(_), Value::Object(_)) => Self::diff(before, after),
                _ => after.clone(),
            };

            changes.insert(key.clone(), change);
        }

        Value::Object(changes)
    }
}

fn rename_keys(value: &Value, rename: &dyn Fn(&str) -> String) -> Value {
    match value {
        Value::Array(list) => {
            Value::Array(list.iter().map(|item| rename_keys(item, rename)).collect())
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (rename(key), rename_keys(value, rename)))
                .collect(),
        ),
        _ => value.clone(),
    }
}

/// Save where the object that starts at `start` ends, and each object inside of it. An
/// object that never ends is `None`. The braces inside a text are not counted.
///
/// A `\` outside a text is never valid, so the objects still open there are `None`. It
/// also keeps the search fast: a `{` that one search saw inside a text starts another
/// search, which stops at the first `\` instead of reading the rest of the text again.
fn find_object_ends(text: &[u8], start: usize, ends: &mut HashMap<usize, Option<usize>>) {
    let mut opened = Vec::new();
    let mut inside_text = false;
    let mut position = start;

    while let Some(byte) = text.get(position) {
        position += 1;

        if inside_text {
            match byte {
                b'\\' => position += 1,
                b'"' => inside_text = false,
                _ => {}
            }

            continue;
        }

        match byte {
            b'"' => inside_text = true,
            b'{' => opened.push(position - 1),
            b'}' => {
                if let Some(begin) = opened.pop() {
                    ends.insert(begin, Some(position));
                }
            }
            b'\\' => break,
            _ => {}
        }

        if opened.is_empty() {
            return;
        }
    }

    for begin in opened {
        ends.insert(begin, None);
    }
}
