use std::ops::Index;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::DatabaseError;

/// One row of a result, as its columns in their order and their values as JSON.
///
/// A `bigint` is a number, a `numeric` a text with every digit, a date a text of
/// ISO 8601, a `bytea` its base64 and an enum its label. `record["email"]` reads a value,
/// `Null` when the column is not there; `get::<T>()` converts it.
///
/// # Examples
///
/// ```
/// use athenna_database::Record;
/// use serde_json::json;
///
/// let record = Record::from_json(json!({ "id": 7, "email": "ana@example.com" }))?;
///
/// assert_eq!(record["email"], "ana@example.com");
/// assert_eq!(record.get::<u64>("id")?, 7);
/// # Ok::<(), athenna_database::DatabaseError>(())
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Record(Map<String, Value>);

/// What `record["missing"]` returns.
static NULL: Value = Value::Null;

impl Record {
    /// A row without columns, for a driver to fill.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Record;
    ///
    /// let mut record = Record::new();
    ///
    /// record.insert("id", 7);
    /// assert_eq!(record["id"], 7);
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// A row of a JSON object. Any other JSON fails.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Decode`] when the value is not an object.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Record;
    /// use serde_json::json;
    ///
    /// assert!(Record::from_json(json!({ "id": 7 })).is_ok());
    /// assert!(Record::from_json(json!([7])).is_err());
    /// ```
    pub fn from_json(value: Value) -> Result<Self, DatabaseError> {
        match value {
            Value::Object(columns) => Ok(Self(columns)),
            _ => Err(DatabaseError::Decode {
                reason: "a row is a JSON object".into(),
            }),
        }
    }

    /// Add a column at the end, or replace its value.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Record;
    ///
    /// let mut record = Record::new();
    ///
    /// record.insert("name", "Ana");
    /// assert_eq!(record.columns().collect::<Vec<_>>(), ["name"]);
    /// ```
    pub fn insert(&mut self, column: impl Into<String>, value: impl Into<Value>) {
        self.0.insert(column.into(), value.into());
    }

    /// Take a column out of the row, as the private columns of a page.
    pub(crate) fn remove(&mut self, column: &str) -> Option<Value> {
        self.0.shift_remove(column)
    }

    /// The value of a column converted to the type asked, as `String` or `Option<i64>`.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Decode`] when the column is not there or its value does not
    /// convert.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Record;
    /// use serde_json::json;
    ///
    /// let record = Record::from_json(json!({ "email": "ana@example.com", "deleted_at": null }))?;
    ///
    /// assert_eq!(record.get::<String>("email")?, "ana@example.com");
    /// assert_eq!(record.get::<Option<String>>("deleted_at")?, None);
    /// assert!(record.get::<String>("name").is_err());
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    pub fn get<T: DeserializeOwned>(&self, column: &str) -> Result<T, DatabaseError> {
        let value = self.0.get(column).ok_or_else(|| DatabaseError::Decode {
            reason: format!(r#"the result has no column "{column}""#),
        })?;

        T::deserialize(value).map_err(|error| DatabaseError::Decode {
            reason: format!(r#"the column "{column}": {}"#, reason(&error)),
        })
    }

    /// Take the value of the column out of the row and convert it, without copying it: the
    /// model of a row reads each column once.
    pub(crate) fn take<T: DeserializeOwned>(&mut self, column: &str) -> Result<T, DatabaseError> {
        let value = self.0.remove(column).ok_or_else(|| DatabaseError::Decode {
            reason: format!(r#"the result has no column "{column}""#),
        })?;

        T::deserialize(value).map_err(|error| DatabaseError::Decode {
            reason: format!(r#"the column "{column}": {}"#, reason(&error)),
        })
    }

    /// The value of a column, `None` when it is not there.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Record;
    /// use serde_json::json;
    ///
    /// let record = Record::from_json(json!({ "id": 7 }))?;
    ///
    /// assert_eq!(record.value("id"), Some(&json!(7)));
    /// assert_eq!(record.value("name"), None);
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    pub fn value(&self, column: &str) -> Option<&Value> {
        self.0.get(column)
    }

    /// The names of the columns, in their order.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Record;
    /// use serde_json::json;
    ///
    /// let record = Record::from_json(json!({ "id": 7, "name": "Ana" }))?;
    ///
    /// assert_eq!(record.columns().collect::<Vec<_>>(), ["id", "name"]);
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    pub fn columns(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    /// How many columns the row has.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Record;
    ///
    /// assert_eq!(Record::new().len(), 0);
    /// ```
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the row has no columns.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Record;
    ///
    /// assert!(Record::new().is_empty());
    /// ```
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The whole row converted to a type with these columns, as a struct of
    /// `#[derive(Deserialize)]`.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Decode`] when a field is missing or does not convert.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Record;
    /// use serde::Deserialize;
    /// use serde_json::json;
    ///
    /// #[derive(Deserialize)]
    /// struct User {
    ///     id: u64,
    ///     name: String,
    /// }
    ///
    /// let user: User = Record::from_json(json!({ "id": 7, "name": "Ana" }))?.deserialize()?;
    ///
    /// assert_eq!(user.name, "Ana");
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    pub fn deserialize<T: DeserializeOwned>(&self) -> Result<T, DatabaseError> {
        T::deserialize(&Value::Object(self.0.clone())).map_err(|error| DatabaseError::Decode {
            reason: reason(&error),
        })
    }

    /// The row as a JSON object.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::Record;
    /// use serde_json::json;
    ///
    /// let record = Record::from_json(json!({ "id": 7 }))?;
    ///
    /// assert_eq!(record.into_json(), json!({ "id": 7 }));
    /// # Ok::<(), athenna_database::DatabaseError>(())
    /// ```
    pub fn into_json(self) -> Value {
        Value::Object(self.0)
    }
}

impl Index<&str> for Record {
    type Output = Value;

    /// The value of a column, `Null` when it is not there.
    fn index(&self, column: &str) -> &Value {
        self.0.get(column).unwrap_or(&NULL)
    }
}

/// Why a value did not convert, without the value: `serde` writes it, as in
/// `invalid type: string "a secret", expected i64`, and an error may reach a log.
pub(crate) fn reason(error: &impl std::fmt::Display) -> String {
    let message = error.to_string();
    let found = ["invalid type: ", "invalid value: ", "unknown variant "]
        .iter()
        .find(|start| message.starts_with(**start));

    match found {
        // What comes after the last `, expected` is written by the type, never by the data.
        Some(start) => match message.rfind(", expected ") {
            Some(at) => format!("{}{}", start.trim_end_matches([':', ' ']), &message[at..]),
            None => start.trim_end_matches([':', ' ']).to_string(),
        },
        None if [
            "missing field",
            "unknown field",
            "duplicate field",
            "invalid length",
        ]
        .iter()
        .any(|start| message.starts_with(start)) =>
        {
            message
        }
        None => "the value does not convert".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::Record;
    use serde_json::json;

    #[test]
    fn take_moves_the_value_out_of_the_row() {
        let mut record = Record::from_json(json!({ "id": 7, "name": "Ana" })).unwrap();

        assert_eq!(record.take::<i64>("id").unwrap(), 7);
        assert!(record.get::<Option<i64>>("id").is_err());
        assert_eq!(record.get::<String>("name").unwrap(), "Ana");
    }
}
