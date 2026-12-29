use base64::Engine;
use base64::alphabet::{STANDARD, URL_SAFE};
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::{Clean, CommonError, Parser, Str};

/// What `encodeURIComponent` of JavaScript keeps as it is.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// Writes with `=` at the end, and reads with or without it.
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// Writes without `=` at the end, and reads with or without it.
const BASE64_URL: GeneralPurpose = GeneralPurpose::new(
    &URL_SAFE,
    GeneralPurposeConfig::new()
        .with_encode_padding(false)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

impl Parser {
    /// The MIME type of a file, by its extension. It is `None` for an unknown one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::path_to_mime("avatars/user.png"), Some("image/png"));
    /// assert_eq!(Parser::path_to_mime("README").unwrap_or("application/octet-stream"), "application/octet-stream");
    /// ```
    pub fn path_to_mime(path: &str) -> Option<&'static str> {
        mime_guess::from_path(path).first_raw()
    }

    /// Write the first level of an object as a form: `name=Ana&age=22`.
    ///
    /// The values are encoded as `encodeURIComponent` does. `null` is empty, and lists
    /// and objects are written as JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let form = Parser::json_to_form_data(&json!({ "name": "Ana Lima", "email": "ana@example.com" }));
    ///
    /// assert_eq!(form, "name=Ana%20Lima&email=ana%40example.com");
    /// ```
    pub fn json_to_form_data(object: &Value) -> String {
        let Some(map) = object.as_object() else {
            return String::new();
        };

        map.iter()
            .map(|(key, value)| {
                let value = match value {
                    Value::Null => String::new(),
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };

                format!("{}={}", encode(key), encode(&value))
            })
            .collect::<Vec<_>>()
            .join("&")
    }

    /// Read a form, or the query of an address, as an object of texts.
    ///
    /// A `?` at the start is ignored, and `+` is a space, as in a form sent by a browser.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let object = Parser::form_data_to_json("?name=Ana+Lima&email=ana%40example.com");
    ///
    /// assert_eq!(object, json!({ "name": "Ana Lima", "email": "ana@example.com" }));
    /// ```
    pub fn form_data_to_json(form: &str) -> Value {
        let form = form.strip_prefix('?').unwrap_or(form);
        let map: Map<String, Value> = form
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                let (key, value) = pair.split_once('=').unwrap_or((pair, ""));

                (decode(key), Value::String(decode(value)))
            })
            .collect();

        Value::Object(map)
    }

    /// The name of an HTTP status in `CONSTANT_CASE`, such as `NOT_FOUND`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::status_code_to_reason(500).as_deref(), Some("INTERNAL_SERVER_ERROR"));
    /// assert_eq!(Parser::status_code_to_reason(299), None);
    /// ```
    pub fn status_code_to_reason(status: u16) -> Option<String> {
        let reason = http::StatusCode::from_u16(status)
            .ok()?
            .canonical_reason()?;

        Some(Str::to_constant_case(reason))
    }

    /// The HTTP status of a name, written in any case: `Not Found`, `not_found`.
    ///
    /// The older names also work, such as `REQUEST_ENTITY_TOO_LARGE` for 413.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::reason_to_status_code("unauthorized"), Some(401));
    /// assert_eq!(Parser::reason_to_status_code("INTERNAL_SERVER_ERROR"), Some(500));
    /// ```
    pub fn reason_to_status_code(reason: &str) -> Option<u16> {
        let reason = Str::to_constant_case(reason);
        let older = OLDER_NAMES.iter().find(|(name, _)| *name == reason);

        older.map(|(_, status)| *status).or_else(|| {
            (100..600)
                .find(|&status| Self::status_code_to_reason(status).as_deref() == Some(&*reason))
        })
    }

    /// Write a value as JSON in base64.
    ///
    /// # Errors
    ///
    /// Fails when the value cannot be written as JSON, such as a map with keys that are
    /// not texts.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// assert_eq!(Parser::object_to_base64(&json!({ "hello": "world" }))?, "eyJoZWxsbyI6IndvcmxkIn0=");
    /// # Ok(())
    /// # }
    /// ```
    pub fn object_to_base64(value: &impl Serialize) -> Result<String, CommonError> {
        Ok(BASE64.encode(to_json(value)?))
    }

    /// Clean a value with [`Clean::deep_clean_object`] and write it in base64. It is
    /// `None` when nothing is left.
    ///
    /// # Errors
    ///
    /// Fails when the value cannot be written as JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// assert_eq!(Parser::object_to_base64_or_none(&json!({ "search": "", "tags": [] }))?, None);
    /// # Ok(())
    /// # }
    /// ```
    pub fn object_to_base64_or_none(value: &impl Serialize) -> Result<Option<String>, CommonError> {
        cleaned(value)?
            .map(|value| Self::object_to_base64(&value))
            .transpose()
    }

    /// Read a value written in base64 by [`object_to_base64`](Parser::object_to_base64).
    ///
    /// # Errors
    ///
    /// Fails when the text is not base64, or what is inside is not the expected JSON.
    /// Check it as any other data that came from outside.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// let object: Value = Parser::base64_to_object("eyJoZWxsbyI6IndvcmxkIn0=")?;
    ///
    /// assert_eq!(object, json!({ "hello": "world" }));
    /// # Ok(())
    /// # }
    /// ```
    pub fn base64_to_object<T: DeserializeOwned>(text: &str) -> Result<T, CommonError> {
        from_json(
            &BASE64
                .decode(text)
                .map_err(|_| CommonError::InvalidBase64)?,
        )
    }

    /// Write a value as JSON in base64 that is safe in an address, without `=`.
    ///
    /// # Errors
    ///
    /// Fails when the value cannot be written as JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// assert_eq!(Parser::object_to_base64_url(&json!({ "hello": "world" }))?, "eyJoZWxsbyI6IndvcmxkIn0");
    /// # Ok(())
    /// # }
    /// ```
    pub fn object_to_base64_url(value: &impl Serialize) -> Result<String, CommonError> {
        Ok(BASE64_URL.encode(to_json(value)?))
    }

    /// Clean a value with [`Clean::deep_clean_object`] and write it in base64 for an
    /// address. It is `None` when nothing is left.
    ///
    /// # Errors
    ///
    /// Fails when the value cannot be written as JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// let cursor = Parser::object_to_base64_url_or_none(&json!({ "page": 2, "search": "" }))?;
    ///
    /// assert_eq!(cursor.as_deref(), Some("eyJwYWdlIjoyfQ"));
    /// # Ok(())
    /// # }
    /// ```
    pub fn object_to_base64_url_or_none(
        value: &impl Serialize,
    ) -> Result<Option<String>, CommonError> {
        cleaned(value)?
            .map(|value| Self::object_to_base64_url(&value))
            .transpose()
    }

    /// Read a value written by [`object_to_base64_url`](Parser::object_to_base64_url).
    ///
    /// # Errors
    ///
    /// Fails when the text is not base64, or what is inside is not the expected JSON.
    /// Check it as any other data that came from outside.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// let object: Value = Parser::base64_url_to_object("eyJoZWxsbyI6IndvcmxkIn0")?;
    ///
    /// assert_eq!(object, json!({ "hello": "world" }));
    /// # Ok(())
    /// # }
    /// ```
    pub fn base64_url_to_object<T: DeserializeOwned>(text: &str) -> Result<T, CommonError> {
        from_json(
            &BASE64_URL
                .decode(text)
                .map_err(|_| CommonError::InvalidBase64)?,
        )
    }

    /// Write an [`HtmlElement`] as HTML.
    ///
    /// The values of the attributes are escaped, so they can come from a user. The
    /// children are written as they are: put only HTML that you trust in them.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let script = HtmlElement::new("script").attribute("type", "module").attribute("src", "/app.js");
    ///
    /// assert_eq!(Parser::json_to_html(&script), r#"<script type="module" src="/app.js"></script>"#);
    /// ```
    pub fn json_to_html(element: &HtmlElement) -> String {
        let tag = name(&element.tag);
        let attributes: String = element
            .attributes
            .iter()
            .filter_map(|(key, value)| match value {
                Value::Bool(true) => Some(format!(" {}", name(key))),
                Value::Null | Value::Bool(false) => None,
                Value::String(text) => Some(format!(" {}=\"{}\"", name(key), escape(text))),
                other => Some(format!(" {}=\"{}\"", name(key), escape(&other.to_string()))),
            })
            .collect();

        match VOID.contains(&tag.to_ascii_lowercase().as_str()) {
            true => format!("<{tag}{attributes} />"),
            false => format!("<{tag}{attributes}>{}</{tag}>", element.children.join("\n")),
        }
    }

    /// Escape a text for HTML and turn each `http` and `https` address into a link.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(
    ///     Parser::link_to_href("See https://athenna.io <b>now</b>"),
    ///     r#"See <a href="https://athenna.io">https://athenna.io</a> &lt;b&gt;now&lt;/b&gt;"#
    /// );
    /// ```
    pub fn link_to_href(text: &str) -> String {
        let mut html = String::with_capacity(text.len());
        let mut rest = text;

        while let Some(start) = find_link(rest) {
            let end = rest[start..]
                .find(char::is_whitespace)
                .map_or(rest.len(), |length| start + length);
            let link = escape(&rest[start..end]);

            html.push_str(&escape(&rest[..start]));
            html.push_str(&format!("<a href=\"{link}\">{link}</a>"));
            rest = &rest[end..];
        }

        html.push_str(&escape(rest));
        html
    }
}

/// An HTML element for [`Parser::json_to_html`].
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let link = HtmlElement::new("link").attribute("rel", "stylesheet").attribute("href", "/app.css");
///
/// assert_eq!(Parser::json_to_html(&link), r#"<link rel="stylesheet" href="/app.css" />"#);
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HtmlElement {
    /// The name of the tag, such as `script`.
    pub tag: String,
    /// The attributes, in order. `true` writes only the name, and `false` or `null`
    /// leaves it out.
    pub attributes: Vec<(String, Value)>,
    /// The HTML inside the element, one per line. It is not escaped.
    pub children: Vec<String>,
}

impl HtmlElement {
    /// Create an element without attributes or children.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::json_to_html(&HtmlElement::new("div")), "<div></div>");
    /// ```
    pub fn new(tag: impl Into<String>) -> Self {
        Self {
            tag: tag.into(),
            ..Self::default()
        }
    }

    /// Add an attribute. `true` writes only the name, and `false` or `null` leaves it out.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let script = HtmlElement::new("script").attribute("async", true).attribute("defer", false);
    ///
    /// assert_eq!(Parser::json_to_html(&script), "<script async></script>");
    /// ```
    pub fn attribute(mut self, name: impl Into<String>, value: impl Into<Value>) -> Self {
        self.attributes.push((name.into(), value.into()));
        self
    }

    /// Add HTML inside the element. It is not escaped, so it must be HTML that you trust.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let script = HtmlElement::new("script").child("window.ready = true");
    ///
    /// assert_eq!(Parser::json_to_html(&script), "<script>window.ready = true</script>");
    /// ```
    pub fn child(mut self, html: impl Into<String>) -> Self {
        self.children.push(html.into());
        self
    }
}

/// The names that changed in RFC 9110, as they were before it.
const OLDER_NAMES: [(&str, u16); 4] = [
    ("MOVED_TEMPORARILY", 302),
    ("REQUEST_ENTITY_TOO_LARGE", 413),
    ("REQUEST_URI_TOO_LONG", 414),
    ("REQUESTED_RANGE_NOT_SATISFIABLE", 416),
];

/// The elements that have no end tag.
const VOID: [&str; 13] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

fn encode(text: &str) -> String {
    utf8_percent_encode(text, COMPONENT).to_string()
}

fn decode(text: &str) -> String {
    percent_decode_str(&text.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

/// Escape the characters that have a meaning in HTML.
pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }

    escaped
}

/// A tag or an attribute name without the characters that could end it early.
fn name(text: &str) -> String {
    text.chars()
        .filter(|character| {
            !character.is_whitespace() && !matches!(character, '"' | '\'' | '<' | '>' | '/' | '=')
        })
        .collect()
}

fn find_link(text: &str) -> Option<usize> {
    let http = text.find("http://");
    let https = text.find("https://");

    match (http, https) {
        (Some(first), Some(second)) => Some(first.min(second)),
        (first, second) => first.or(second),
    }
}

fn to_json(value: &impl Serialize) -> Result<Vec<u8>, CommonError> {
    serde_json::to_vec(value).map_err(|error| invalid_json(&error))
}

fn from_json<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, CommonError> {
    serde_json::from_slice(bytes).map_err(|error| invalid_json(&error))
}

fn invalid_json(error: &serde_json::Error) -> CommonError {
    CommonError::InvalidData {
        format: "JSON",
        reason: error.to_string(),
    }
}

/// The value without what is empty, or `None` when nothing is left.
fn cleaned(value: &impl Serialize) -> Result<Option<Value>, CommonError> {
    let value = serde_json::to_value(value).map_err(|error| invalid_json(&error))?;
    let value = Clean::deep_clean_object(&value);
    let is_empty = match &value {
        Value::Object(map) => map.is_empty(),
        Value::Array(list) => list.is_empty(),
        Value::Null => true,
        _ => false,
    };

    Ok((!is_empty).then_some(value))
}
