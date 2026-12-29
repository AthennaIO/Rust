use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::net::{IpAddr, Ipv6Addr, SocketAddr};

use serde::de::IgnoredAny;

use crate::{Ulid, Uuid, Value};

/// Check what a value is.
///
/// There are three groups:
///
/// - **Formats of a text**: [`uuid`](Is::uuid), [`cpf`](Is::cpf), [`ip`](Is::ip).
/// - **Presence**: [`defined`](Is::defined), [`null`](Is::null) and
///   [`empty`](Is::empty).
/// - **Type of a JSON value**: [`string`](Is::string), [`array`](Is::array). They only
///   accept [`Value`], because the type of everything else is known by the compiler.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let body = json!({ "id": "50bc9524-c4b3-11ec-9d64-0242ac120002", "tags": [] });
///
/// assert!(Is::string(&body["id"]));
/// assert!(Is::empty(&body["tags"]));
/// assert!(!Is::defined(&body["name"]));
/// ```
pub struct Is;

/// Formats of a text.
impl Is {
    /// Check if a text is a UUID, of any version.
    ///
    /// A UUID with a prefix, such as `user::50bc...`, is not one. Remove the prefix
    /// first with [`Str::remove_prefix`](crate::Str::remove_prefix).
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::uuid("50bc9524-c4b3-11ec-9d64-0242ac120002"));
    /// assert!(!Is::uuid("50bc9524"));
    /// ```
    pub fn uuid(text: &str) -> bool {
        // The library also accepts `{...}`, `urn:uuid:...` and a text without hyphens.
        text.len() == 36 && Uuid::parse_str(text).is_ok()
    }

    /// Check if a text is a ULID, in uppercase and without a prefix.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::ulid("01ARZ3NDEKTSV4RRFFQ69G5FAV"));
    /// assert!(!Is::ulid("01ARZ3NDEK"));
    /// ```
    pub fn ulid(text: &str) -> bool {
        // The first check refuses what the library would accept and change, such as
        // lowercase letters. The last one refuses a number that does not fit in 128 bits.
        !text.bytes().any(|byte| byte.is_ascii_lowercase())
            && Ulid::from_string(text).is_ok_and(|ulid| ulid.to_string() == text)
    }

    /// Check if a text is valid JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::json(r#"{ "name": "Ana" }"#));
    /// assert!(!Is::json("Ana"));
    /// ```
    pub fn json(text: &str) -> bool {
        serde_json::from_str::<IgnoredAny>(text).is_ok()
    }

    /// Check if a text is an IP, version 4 or 6. It may have `http://`, a port and a path.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::ip("127.0.0.1"));
    /// assert!(Is::ip("https://127.0.0.1:3000/users"));
    /// assert!(Is::ip("::1"));
    /// assert!(!Is::ip("http://localhost:3000"));
    /// ```
    pub fn ip(text: &str) -> bool {
        let host = text
            .strip_prefix("https://")
            .or(text.strip_prefix("http://"))
            .unwrap_or(text);
        let host = host.split('/').next().unwrap_or(host);
        let without_brackets = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'));

        // The brackets are only for an IPv6: `[::1]`, never `[127.0.0.1]`.
        host.parse::<SocketAddr>().is_ok()
            || match without_brackets {
                Some(inside) => inside.parse::<Ipv6Addr>().is_ok(),
                None => host.parse::<IpAddr>().is_ok(),
            }
    }

    /// Check if a text has the format of a CEP, the Brazilian postal code.
    ///
    /// It does not tell if the address exists.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::cep("43710-130"));
    /// assert!(Is::cep("43710130"));
    /// assert!(!Is::cep("4371"));
    /// ```
    pub fn cep(text: &str) -> bool {
        unmask(text, "00.000-000").is_some_and(|cep| cep.iter().any(|digit| *digit != 0))
    }

    /// Check if a text is a CPF, the Brazilian document of a person.
    ///
    /// The dots and the hyphen are optional. It checks the last two digits, so most
    /// typing mistakes are refused.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::cpf("529.461.090-62"));
    /// assert!(Is::cpf("52946109062"));
    /// assert!(!Is::cpf("111.111.111-11"));
    /// ```
    pub fn cpf(text: &str) -> bool {
        unmask(text, "000.000.000-00").is_some_and(|cpf| has_check_digits(&cpf, 11))
    }

    /// Check if a text is a CNPJ, the Brazilian document of a company.
    ///
    /// It accepts the CNPJ with letters, which exists since July 2026. The dots, the
    /// slash and the hyphen are optional.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::cnpj("31.017.771/0001-15"));
    /// assert!(Is::cnpj("12.ABC.345/01DE-35"));
    /// assert!(!Is::cnpj("31.017.771/0001-16"));
    /// ```
    pub fn cnpj(text: &str) -> bool {
        unmask(text, "XX.XXX.XXX/XXXX-00").is_some_and(|cnpj| has_check_digits(&cnpj, 9))
    }

    /// Check if a path is a stylesheet: `.css`, `.scss`, `.less` and similar.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::css_path("resources/css/app.scss"));
    /// assert!(Is::css_path("app.css?v=2"));
    /// assert!(!Is::css_path("app.js"));
    /// ```
    pub fn css_path(path: &str) -> bool {
        let path = path.split('?').next().unwrap_or(path);
        let extension = path.rsplit_once('.').map(|(_, extension)| extension);

        matches!(
            extension,
            Some("css" | "less" | "sass" | "scss" | "styl" | "stylus" | "pcss" | "postcss")
        )
    }
}

/// Presence of a value.
impl Is {
    /// Check if there is a value.
    ///
    /// To use the value right after, `if let Some(name) = name` does both at once.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let name = Some("Ana");
    ///
    /// assert!(Is::defined(&name));
    /// assert!(!Is::defined(&json!({})["name"]));
    /// ```
    pub fn defined(value: &impl MaybeNull) -> bool {
        !value.is_null()
    }

    /// Check if there is no value: `None`, or `null` in a JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let name: Option<String> = None;
    ///
    /// assert!(Is::null(&name));
    /// assert!(Is::null(&json!(null)));
    /// ```
    pub fn null(value: &impl MaybeNull) -> bool {
        value.is_null()
    }

    /// Another name for [`null`](Is::null), because Rust has no `undefined`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::undefined(&json!({ "name": "Ana" })["age"]));
    /// ```
    pub fn undefined(value: &impl MaybeNull) -> bool {
        Self::null(value)
    }

    /// Check if a value has nothing inside: a text, a list, a map, an `Option` or a JSON.
    ///
    /// A text with only spaces is empty. In a JSON, `null`, `0` and `false` are too.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::empty("  "));
    /// assert!(Is::empty(&Vec::<u8>::new()));
    /// assert!(!Is::empty(&Some("Ana")));
    /// ```
    pub fn empty(value: &(impl MaybeEmpty + ?Sized)) -> bool {
        value.has_nothing()
    }
}

/// Type of a JSON value.
impl Is {
    /// Get the name of the type of a JSON value.
    ///
    /// It is `null`, `boolean`, `number`, `string`, `array` or `object`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Is::kind_of(&json!([1, 2])), "array");
    /// ```
    pub fn kind_of(value: &Value) -> &'static str {
        match value {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        }
    }

    /// Check if a JSON value is a text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::string(&json!("Ana")));
    /// ```
    pub fn string(value: &Value) -> bool {
        value.is_string()
    }

    /// Check if a JSON value is a number, with or without decimals.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::number(&json!(10.5)));
    /// assert!(!Is::number(&json!("10")));
    /// ```
    pub fn number(value: &Value) -> bool {
        value.is_number()
    }

    /// Check if a JSON value is a number without decimals. `10.0` is one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::integer(&json!(10)));
    /// assert!(!Is::integer(&json!(10.5)));
    /// ```
    pub fn integer(value: &Value) -> bool {
        value.is_number() && value.as_f64().is_none_or(|number| number.fract() == 0.0)
    }

    /// Check if a JSON value is a number with decimals, such as `10.5`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::float(&json!(10.5)));
    /// assert!(!Is::float(&json!(10)));
    /// ```
    pub fn float(value: &Value) -> bool {
        value.is_number() && !Self::integer(value)
    }

    /// Check if a JSON value is `true` or `false`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::boolean(&json!(false)));
    /// ```
    pub fn boolean(value: &Value) -> bool {
        value.is_boolean()
    }

    /// Check if a JSON value is an object, such as `{ "name": "Ana" }`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::object(&json!({ "name": "Ana" })));
    /// assert!(!Is::object(&json!(["Ana"])));
    /// ```
    pub fn object(value: &Value) -> bool {
        value.is_object()
    }

    /// Check if a JSON value is a list.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::array(&json!(["Ana", "Bia"])));
    /// ```
    pub fn array(value: &Value) -> bool {
        value.is_array()
    }

    /// Check if a JSON value is a list with at least one item, and only objects.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Is::array_of_objects(&json!([{ "name": "Ana" }])));
    /// assert!(!Is::array_of_objects(&json!([])));
    /// ```
    pub fn array_of_objects(value: &Value) -> bool {
        value
            .as_array()
            .is_some_and(|items| !items.is_empty() && items.iter().all(Value::is_object))
    }
}

/// The computer where the application runs.
impl Is {
    /// Check if the application was compiled for Linux.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Is::linux(), std::env::consts::OS == "linux");
    /// ```
    pub fn linux() -> bool {
        cfg!(target_os = "linux")
    }

    /// Check if the application was compiled for macOS.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Is::mac(), std::env::consts::OS == "macos");
    /// ```
    pub fn mac() -> bool {
        cfg!(target_os = "macos")
    }

    /// Check if the application was compiled for Windows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Is::windows(), std::env::consts::OS == "windows");
    /// ```
    pub fn windows() -> bool {
        cfg!(target_os = "windows")
    }
}

/// What [`Is::defined`] and [`Is::null`] accept.
pub trait MaybeNull {
    /// Tell if there is no value.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::MaybeNull;
    ///
    /// assert!(MaybeNull::is_null(&None::<u8>));
    /// ```
    fn is_null(&self) -> bool;
}

impl<T> MaybeNull for Option<T> {
    fn is_null(&self) -> bool {
        self.is_none()
    }
}

impl MaybeNull for Value {
    fn is_null(&self) -> bool {
        Value::is_null(self)
    }
}

/// What [`Is::empty`] accepts. Implement it to use a type of the project there.
pub trait MaybeEmpty {
    /// Tell if there is nothing inside.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::{Is, MaybeEmpty};
    ///
    /// struct Cart {
    ///     products: Vec<String>,
    /// }
    ///
    /// impl MaybeEmpty for Cart {
    ///     fn has_nothing(&self) -> bool {
    ///         self.products.is_empty()
    ///     }
    /// }
    ///
    /// assert!(Is::empty(&Cart { products: vec![] }));
    /// ```
    fn has_nothing(&self) -> bool;
}

impl MaybeEmpty for str {
    fn has_nothing(&self) -> bool {
        self.trim().is_empty()
    }
}

impl MaybeEmpty for String {
    fn has_nothing(&self) -> bool {
        self.as_str().has_nothing()
    }
}

impl<T: MaybeEmpty + ?Sized> MaybeEmpty for &T {
    fn has_nothing(&self) -> bool {
        (**self).has_nothing()
    }
}

impl<T: MaybeEmpty> MaybeEmpty for Option<T> {
    fn has_nothing(&self) -> bool {
        self.as_ref().is_none_or(MaybeEmpty::has_nothing)
    }
}

impl<T> MaybeEmpty for [T] {
    fn has_nothing(&self) -> bool {
        self.is_empty()
    }
}

impl<T, const SIZE: usize> MaybeEmpty for [T; SIZE] {
    fn has_nothing(&self) -> bool {
        SIZE == 0
    }
}

impl<T> MaybeEmpty for Vec<T> {
    fn has_nothing(&self) -> bool {
        self.is_empty()
    }
}

impl<K, V, S> MaybeEmpty for HashMap<K, V, S> {
    fn has_nothing(&self) -> bool {
        self.is_empty()
    }
}

impl<K, V> MaybeEmpty for BTreeMap<K, V> {
    fn has_nothing(&self) -> bool {
        self.is_empty()
    }
}

impl<T, S> MaybeEmpty for HashSet<T, S> {
    fn has_nothing(&self) -> bool {
        self.is_empty()
    }
}

impl<T> MaybeEmpty for BTreeSet<T> {
    fn has_nothing(&self) -> bool {
        self.is_empty()
    }
}

impl MaybeEmpty for Value {
    fn has_nothing(&self) -> bool {
        match self {
            Value::Null => true,
            Value::Bool(value) => !value,
            Value::Number(value) => value.as_f64() == Some(0.0),
            Value::String(value) => value.has_nothing(),
            Value::Array(value) => value.is_empty(),
            Value::Object(value) => value.is_empty(),
        }
    }
}

/// Read a document that may have symbols, such as `529.461.090-62`.
///
/// In the mask, `0` is a digit and `X` is a digit or a letter. The other characters
/// are optional, but only in their own place. A letter is worth its position in the
/// ASCII table less 48, which is the rule of the CNPJ: `0` is 0 and `A` is 17.
fn unmask(text: &str, mask: &str) -> Option<Vec<u32>> {
    let mut text = text.chars().peekable();
    let mut values = Vec::with_capacity(mask.len());

    for symbol in mask.chars() {
        match symbol {
            '0' => values.push(text.next()?.to_digit(10)?),
            'X' => {
                let character = text.next().filter(char::is_ascii_alphanumeric)?;

                values.push(u32::from(character.to_ascii_uppercase()) - 48);
            }
            _ => {
                text.next_if_eq(&symbol);
            }
        }
    }

    text.next().is_none().then_some(values)
}

/// Check the last two digits of a CPF or CNPJ. Both use the same calculation, and only
/// the highest weight changes: 11 in a CPF and 9 in a CNPJ.
fn has_check_digits(values: &[u32], highest_weight: u32) -> bool {
    let is_repeated = values.iter().all(|value| *value == values[0]);
    let is_right = |position: usize| {
        let weights = (2..=highest_weight).cycle();
        let sum: u32 = values[..position]
            .iter()
            .rev()
            .zip(weights)
            .map(|(a, b)| a * b)
            .sum();
        let digit = match sum % 11 {
            0 | 1 => 0,
            rest => 11 - rest,
        };

        values[position] == digit
    };

    !is_repeated && is_right(values.len() - 2) && is_right(values.len() - 1)
}
