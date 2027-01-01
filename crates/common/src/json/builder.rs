use serde_json::{Map, Value};

use super::{compare, path};
use crate::Parser;

/// Build a JSON object key by key, with paths such as `details.car.name`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let mut user = Json::builder();
///
/// user.set("name", "Ana")
///     .set("details.car.name", "BMW E46 M3")
///     .set("deleted_at", None::<String>);
///
/// assert_eq!(
///     user.object(),
///     &json!({ "name": "Ana", "details": { "car": { "name": "BMW E46 M3" } }, "deleted_at": null })
/// );
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectBuilder {
    object: Value,
    ignore_null: bool,
    default_value: Option<Value>,
}

impl Default for ObjectBuilder {
    fn default() -> Self {
        Self {
            object: Value::Object(Map::new()),
            ignore_null: false,
            default_value: None,
        }
    }
}

impl From<Value> for ObjectBuilder {
    fn from(object: Value) -> Self {
        Self {
            object,
            ..Self::default()
        }
    }
}

impl ObjectBuilder {
    /// Start an empty object. It is the same as [`Json::builder`](crate::Json::builder).
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(ObjectBuilder::new().object(), &json!({}));
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Skip the keys whose value is `null`, instead of writing them.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let mut user = Json::builder();
    ///
    /// user.ignore_null().set("name", "Ana").set("email", None::<String>);
    ///
    /// assert_eq!(user.object(), &json!({ "name": "Ana" }));
    /// ```
    pub fn ignore_null(&mut self) -> &mut Self {
        self.ignore_null = true;
        self
    }

    /// Write this value in the place of every `null`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let mut user = Json::builder();
    ///
    /// user.default_value("unknown").set("name", None::<String>);
    ///
    /// assert_eq!(user.object(), &json!({ "name": "unknown" }));
    /// ```
    pub fn default_value(&mut self, value: impl Into<Value>) -> &mut Self {
        self.default_value = Some(value.into());
        self
    }

    /// Write a value. A `None` becomes `null`.
    ///
    /// When the value is `null`, the [`default_value`](ObjectBuilder::default_value) is
    /// written instead, and with [`ignore_null`](ObjectBuilder::ignore_null) nothing is.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let mut user = Json::builder();
    ///
    /// user.set("name", "Ana").set("tags[0]", "admin");
    ///
    /// assert_eq!(user.object(), &json!({ "name": "Ana", "tags": ["admin"] }));
    /// ```
    pub fn set(&mut self, key: &str, value: impl Into<Value>) -> &mut Self {
        let value = value.into();

        if !value.is_null() {
            path::set(&mut self.object, key, value);
        } else if let Some(default) = &self.default_value {
            path::set(&mut self.object, key, default.clone());
        } else if !self.ignore_null {
            path::set(&mut self.object, key, Value::Null);
        }

        self
    }

    /// Write a value, or `default` when the value is `null`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let nickname: Option<String> = None;
    /// let mut user = Json::builder();
    ///
    /// user.set_or("nickname", nickname, "Ana");
    ///
    /// assert_eq!(user.object(), &json!({ "nickname": "Ana" }));
    /// ```
    pub fn set_or(
        &mut self,
        key: &str,
        value: impl Into<Value>,
        default: impl Into<Value>,
    ) -> &mut Self {
        let value = value.into();

        match value.is_null() {
            true => self.set(key, default),
            false => self.set(key, value),
        }
    }

    /// Change the whole object.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let mut user = Json::builder();
    ///
    /// user.set_object(json!({ "name": "Ana", "age": 22 }));
    ///
    /// assert_eq!(user.get("age"), Some(&json!(22)));
    /// ```
    pub fn set_object(&mut self, object: impl Into<Value>) -> &mut Self {
        self.object = object.into();
        self
    }

    /// Remove a key. The others keep their order.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let mut user = ObjectBuilder::from(json!({ "name": "Ana", "car": { "name": "BMW", "color": "white" } }));
    ///
    /// user.delete("car.color");
    ///
    /// assert_eq!(user.object(), &json!({ "name": "Ana", "car": { "name": "BMW" } }));
    /// ```
    pub fn delete(&mut self, key: &str) -> &mut Self {
        path::remove(&mut self.object, key);
        self
    }

    /// Find a value. A `null` that was written is `Some(&Value::Null)`.
    ///
    /// For a default, write `.get("key").unwrap_or(&default)`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = ObjectBuilder::from(json!({ "details": { "car": { "name": "BMW" } } }));
    ///
    /// assert_eq!(user.get("details.car.name"), Some(&json!("BMW")));
    /// assert_eq!(user.get("details.job"), None);
    /// ```
    pub fn get(&self, key: &str) -> Option<&Value> {
        path::get(&self.object, key)
    }

    /// The whole object.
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
    pub fn object(&self) -> &Value {
        &self.object
    }

    /// Take the object out of the builder.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let mut user = Json::builder();
    ///
    /// user.set("name", "Ana");
    ///
    /// let object: Value = user.into_value();
    /// ```
    pub fn into_value(self) -> Value {
        self.object
    }

    /// A copy of the object without some keys. See [`Json::omit`](crate::Json::omit).
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = ObjectBuilder::from(json!({ "name": "Ana", "age": 22 }));
    ///
    /// assert_eq!(user.omit(&["name"]), json!({ "age": 22 }));
    /// ```
    pub fn omit(&self, keys: &[&str]) -> Value {
        path::omit(&self.object, keys)
    }

    /// A copy of the object with only some keys. See [`Json::pick`](crate::Json::pick).
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = ObjectBuilder::from(json!({ "name": "Ana", "age": 22 }));
    ///
    /// assert_eq!(user.pick(&["name"]), json!({ "name": "Ana" }));
    /// ```
    pub fn pick(&self, keys: &[&str]) -> Value {
        path::pick(&self.object, keys)
    }

    /// The keys of the first level, in order.
    ///
    /// To change each one, use `.map()`: `user.keys().map(|key| key.to_uppercase())`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = ObjectBuilder::from(json!({ "name": "Ana", "age": 22 }));
    ///
    /// assert_eq!(user.keys().collect::<Vec<_>>(), ["name", "age"]);
    /// ```
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.object
            .as_object()
            .into_iter()
            .flat_map(|map| map.keys().map(String::as_str))
    }

    /// The values of the first level, in order.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = ObjectBuilder::from(json!({ "name": "Ana", "age": 22 }));
    ///
    /// assert_eq!(user.values().collect::<Vec<_>>(), [&json!("Ana"), &json!(22)]);
    /// ```
    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.object
            .as_object()
            .into_iter()
            .flat_map(|map| map.values())
    }

    /// The keys and the values of the first level, in order.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = ObjectBuilder::from(json!({ "name": "Ana" }));
    ///
    /// assert_eq!(user.entries().collect::<Vec<_>>(), [("name", &json!("Ana"))]);
    /// ```
    pub fn entries(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.object
            .as_object()
            .into_iter()
            .flat_map(|map| map.iter().map(|(key, value)| (key.as_str(), value)))
    }

    /// Check if a key has one of the values. Numbers are compared by their value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = ObjectBuilder::from(json!({ "role": "admin" }));
    ///
    /// assert!(user.is("role", ["admin", "owner"]));
    /// ```
    pub fn is<Item: Into<Value>>(&self, key: &str, values: impl IntoIterator<Item = Item>) -> bool {
        let Some(found) = self.get(key) else {
            return false;
        };

        values
            .into_iter()
            .any(|value| compare::same(found, &value.into()))
    }

    /// Check if a key has none of the values.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = ObjectBuilder::from(json!({ "role": "admin" }));
    ///
    /// assert!(user.is_not("role", ["guest"]));
    /// ```
    pub fn is_not<Item: Into<Value>>(
        &self,
        key: &str,
        values: impl IntoIterator<Item = Item>,
    ) -> bool {
        !self.is(key, values)
    }

    /// Check if a key exists and is not `null`. `0`, `false` and `""` exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = ObjectBuilder::from(json!({ "age": 0, "deleted_at": null }));
    ///
    /// assert!(user.exists("age"));
    /// assert!(!user.exists("deleted_at"));
    /// ```
    pub fn exists(&self, key: &str) -> bool {
        self.get(key).is_some_and(|value| !value.is_null())
    }

    /// Check if a key does not exist, or is `null`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Json::builder().not_exists("name"));
    /// ```
    pub fn not_exists(&self, key: &str) -> bool {
        !self.exists(key)
    }

    /// Check if all the keys exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = ObjectBuilder::from(json!({ "name": "Ana", "car": { "name": "BMW" } }));
    ///
    /// assert!(user.exists_all(&["name", "car", "car.name"]));
    /// ```
    pub fn exists_all(&self, keys: &[&str]) -> bool {
        keys.iter().all(|key| self.exists(key))
    }

    /// Check if at least one of the keys does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = ObjectBuilder::from(json!({ "name": "Ana" }));
    ///
    /// assert!(user.not_exists_all(&["name", "age"]));
    /// ```
    pub fn not_exists_all(&self, keys: &[&str]) -> bool {
        !self.exists_all(keys)
    }
}

impl Parser {
    /// Put an object inside an [`ObjectBuilder`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let builder = Parser::object_to_builder(json!({ "hello": "world" }));
    ///
    /// assert_eq!(builder.object(), &json!({ "hello": "world" }));
    /// ```
    pub fn object_to_builder(object: Value) -> ObjectBuilder {
        ObjectBuilder::from(object)
    }

    /// Put each object of a list inside an [`ObjectBuilder`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let builders = Parser::array_object_to_array_builder(vec![json!({ "id": 1 }), json!({ "id": 2 })]);
    ///
    /// assert_eq!(builders[1].get("id"), Some(&json!(2)));
    /// ```
    pub fn array_object_to_array_builder(objects: Vec<Value>) -> Vec<ObjectBuilder> {
        objects.into_iter().map(ObjectBuilder::from).collect()
    }
}
