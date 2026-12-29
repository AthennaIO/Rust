//! What a request sends.

use std::fmt::{self, Debug};

use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::Value;

/// What a request sends: JSON, a text, bytes or a form with files. See
/// [`HttpClientBuilder::body`](crate::HttpClientBuilder::body).
///
/// # Examples
///
/// ```
/// # use athenna_common::prelude::*;
/// use athenna_common::Body;
///
/// assert_eq!(Body::from(json!({ "name": "Ana" })), Body::Json(json!({ "name": "Ana" })));
/// assert_eq!(Body::from("hello"), Body::Text("hello".to_string()));
/// ```
#[derive(Clone, PartialEq)]
pub enum Body {
    /// JSON, sent with `content-type: application/json`.
    Json(Value),
    /// A text, sent as it is.
    Text(String),
    /// Bytes, sent as they are.
    Bytes(Vec<u8>),
    /// A form with texts and files, sent as `multipart/form-data`.
    Form(FormData),
}

impl From<Value> for Body {
    fn from(value: Value) -> Self {
        Self::Json(value)
    }
}

impl From<String> for Body {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&str> for Body {
    fn from(text: &str) -> Self {
        Self::Text(text.to_string())
    }
}

impl From<Vec<u8>> for Body {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Bytes(bytes)
    }
}

impl From<&[u8]> for Body {
    fn from(bytes: &[u8]) -> Self {
        Self::Bytes(bytes.to_vec())
    }
}

impl From<FormData> for Body {
    fn from(form: FormData) -> Self {
        Self::Form(form)
    }
}

/// Bytes and files are written by their size, so a log never receives a whole file.
impl Debug for Body {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(value) => formatter.debug_tuple("Json").field(value).finish(),
            Self::Text(text) => formatter.debug_tuple("Text").field(text).finish(),
            Self::Bytes(bytes) => write!(formatter, "Bytes({} bytes)", bytes.len()),
            Self::Form(form) => formatter.debug_tuple("Form").field(form).finish(),
        }
    }
}

/// As JSON, to write in a log: bytes and files are written by their size.
impl Serialize for Body {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Json(value) => value.serialize(serializer),
            Self::Text(text) => serializer.serialize_str(text),
            Self::Bytes(bytes) => serializer.serialize_str(&format!("<{} bytes>", bytes.len())),
            Self::Form(form) => form.serialize(serializer),
        }
    }
}

/// A form with texts and files, as `FormData` of JavaScript. It is sent as
/// `multipart/form-data`.
///
/// # Examples
///
/// ```
/// # use athenna_common::FormData;
/// let form = FormData::new()
///     .append("name", "Ana")
///     .append_file("avatar", vec![1, 2, 3], "avatar.png");
/// ```
#[derive(Clone, Default, PartialEq)]
pub struct FormData {
    parts: Vec<(String, FormValue)>,
}

#[derive(Clone, PartialEq)]
enum FormValue {
    Text(String),
    File { content: Vec<u8>, file_name: String },
}

impl FormData {
    /// An empty form.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::FormData;
    /// let form = FormData::new();
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a text to the form.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::FormData;
    /// let form = FormData::new().append("name", "Ana");
    /// ```
    pub fn append(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.parts
            .push((name.into(), FormValue::Text(value.into())));
        self
    }

    /// Add a file to the form. Its type comes from the extension of its name.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::FormData;
    /// let form = FormData::new().append_file("avatar", vec![1, 2, 3], "avatar.png");
    /// ```
    pub fn append_file(
        mut self,
        name: impl Into<String>,
        content: impl Into<Vec<u8>>,
        file_name: impl Into<String>,
    ) -> Self {
        let file = FormValue::File {
            content: content.into(),
            file_name: file_name.into(),
        };

        self.parts.push((name.into(), file));
        self
    }

    /// The form of reqwest. It is created again for each try, because reqwest sends it
    /// only once.
    pub(crate) fn to_multipart(&self) -> reqwest::multipart::Form {
        self.parts.iter().fold(
            reqwest::multipart::Form::new(),
            |form, (name, value)| match value {
                FormValue::Text(text) => form.text(name.clone(), text.clone()),
                FormValue::File { content, file_name } => {
                    let mime = mime_guess::from_path(file_name).first_or_octet_stream();
                    let part = reqwest::multipart::Part::bytes(content.clone())
                        .file_name(file_name.clone());
                    let part = match part.mime_str(mime.essence_str()) {
                        Ok(part) => part,
                        Err(_) => reqwest::multipart::Part::bytes(content.clone())
                            .file_name(file_name.clone()),
                    };

                    form.part(name.clone(), part)
                }
            },
        )
    }
}

impl Debug for FormData {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut map = formatter.debug_map();

        for (name, value) in &self.parts {
            match value {
                FormValue::Text(text) => map.entry(name, text),
                FormValue::File { content, file_name } => {
                    map.entry(name, &format_args!("{file_name} ({} bytes)", content.len()))
                }
            };
        }

        map.finish()
    }
}

impl Serialize for FormData {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.parts.len()))?;

        for (name, value) in &self.parts {
            match value {
                FormValue::Text(text) => map.serialize_entry(name, text)?,
                FormValue::File { content, file_name } => {
                    map.serialize_entry(name, &format!("<{file_name}, {} bytes>", content.len()))?
                }
            }
        }

        map.end()
    }
}
