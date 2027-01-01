//! The checks of the rules of `#[validate(...)]`. The code of the derive calls them.
//!
//! Each check is generic over a trait, so a rule on a type that has no meaning for it,
//! as `email` on a number, fails when the project compiles.

use std::borrow::Cow;
use std::net::{IpAddr, Ipv4Addr};

use athenna_common::{Exception, Str, Value, json};
use regex::Regex;
use serde::Serialize;

use crate::Password;
use crate::context::Context;
use crate::file::{File, Files};

/// A value made of text.
#[doc(hidden)]
pub trait Text {
    /// The text.
    fn text(&self) -> &str;
}

impl Text for String {
    fn text(&self) -> &str {
        self
    }
}

impl Text for Password {
    fn text(&self) -> &str {
        self.expose()
    }
}

/// A value with a size: the characters of a text, or the items of a list or a map.
#[doc(hidden)]
pub trait Length {
    /// The size.
    fn length(&self) -> usize;

    /// The ids of the rules `min_length`, `max_length` and `fixed_length` for this value.
    fn rules(&self) -> [&'static str; 3] {
        ["min_length", "max_length", "fixed_length"]
    }
}

impl Length for String {
    fn length(&self) -> usize {
        self.chars().count()
    }
}

impl Length for Password {
    fn length(&self) -> usize {
        self.expose().chars().count()
    }
}

/// The size of a list or of a map, before its items are read.
#[doc(hidden)]
pub struct Size {
    length: usize,
    record: bool,
}

impl Size {
    /// The size of a list.
    #[doc(hidden)]
    pub fn list(length: usize) -> Self {
        Self {
            length,
            record: false,
        }
    }

    /// The size of a map.
    #[doc(hidden)]
    pub fn record(length: usize) -> Self {
        Self {
            length,
            record: true,
        }
    }
}

impl Length for Size {
    fn length(&self) -> usize {
        self.length
    }

    fn rules(&self) -> [&'static str; 3] {
        if self.record {
            [
                "record.min_length",
                "record.max_length",
                "record.fixed_length",
            ]
        } else {
            ["array.min_length", "array.max_length", "array.fixed_length"]
        }
    }
}

/// A number, compared as `f64`.
#[doc(hidden)]
pub trait Number {
    /// The number as `f64`.
    fn as_f64(&self) -> f64;
}

macro_rules! numbers {
    ($($kind:ty),*) => {$(
        impl Number for $kind {
            #[allow(clippy::cast_precision_loss, clippy::cast_lossless)]
            fn as_f64(&self) -> f64 {
                *self as f64
            }
        }
    )*};
}

numbers!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f64
);

impl Number for f32 {
    fn as_f64(&self) -> f64 {
        // `1.1f32 as f64` is `1.100000023841858`. Its shortest text is `1.1`.
        self.to_string().parse().unwrap_or(f64::from(*self))
    }
}

/// A number for the message: `5`, not `5.0`.
#[allow(clippy::cast_possible_truncation)]
fn shown(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 9e15 {
        json!(number as i64)
    } else {
        json!(number)
    }
}

/// Remove the spaces at the start and at the end.
#[doc(hidden)]
pub fn trim(value: &mut String) {
    let trimmed = value.trim();

    if trimmed.len() != value.len() {
        *value = trimmed.to_string();
    }
}

/// Write in lower case.
#[doc(hidden)]
pub fn to_lower_case(value: &mut String) {
    *value = value.to_lowercase();
}

/// Write in upper case.
#[doc(hidden)]
pub fn to_upper_case(value: &mut String) {
    *value = value.to_uppercase();
}

/// Write in `camelCase`.
#[doc(hidden)]
pub fn to_camel_case(value: &mut String) {
    *value = Str::to_camel_case(value);
}

/// Replace the characters of HTML by their entities.
#[doc(hidden)]
pub fn escape(value: &mut String) {
    if !value.contains(['&', '<', '>', '"', '\'', '/', '`']) {
        return;
    }

    let mut text = String::with_capacity(value.len() + 16);

    for char in value.chars() {
        match char {
            '&' => text.push_str("&amp;"),
            '<' => text.push_str("&lt;"),
            '>' => text.push_str("&gt;"),
            '"' => text.push_str("&quot;"),
            '\'' => text.push_str("&#x27;"),
            '/' => text.push_str("&#x2F;"),
            '`' => text.push_str("&#96;"),
            other => text.push(other),
        }
    }

    *value = text;
}

/// At least `min` characters or items.
#[doc(hidden)]
pub fn min_length(value: &impl Length, min: usize, cx: &mut Context) {
    if value.length() < min {
        cx.report(value.rules()[0], Some(json!({ "min": min })));
    }
}

/// At most `max` characters or items.
#[doc(hidden)]
pub fn max_length(value: &impl Length, max: usize, cx: &mut Context) {
    if value.length() > max {
        cx.report(value.rules()[1], Some(json!({ "max": max })));
    }
}

/// Exactly `size` characters or items.
#[doc(hidden)]
pub fn fixed_length(value: &impl Length, size: usize, cx: &mut Context) {
    if value.length() != size {
        cx.report(value.rules()[2], Some(json!({ "size": size })));
    }
}

fn check(passed: bool, rule: &'static str, cx: &mut Context) {
    if !passed {
        cx.report(rule, None);
    }
}

/// An email address, as `ana@example.com`.
#[doc(hidden)]
pub fn email(value: &impl Text, cx: &mut Context) {
    check(is_email(value.text()), "email", cx);
}

fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.rsplit_once('@') else {
        return false;
    };

    let local_ok = !local.is_empty()
        && local.len() <= 64
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && local
            .chars()
            .all(|char| char.is_alphanumeric() || "!#$%&'*+-/=?^_`{|}~.".contains(char));

    local_ok && text.len() <= 254 && is_domain(domain)
}

fn is_domain(domain: &str) -> bool {
    let Some((_, last)) = domain.rsplit_once('.') else {
        return false;
    };

    last.chars().count() >= 2
        && !last.chars().all(|char| char.is_ascii_digit())
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|char| char.is_alphanumeric() || char == '-')
        })
}

/// A URL with `http`, `https` or `ftp`, as `https://example.com`, or with no scheme, as
/// `example.com`.
#[doc(hidden)]
pub fn url(value: &impl Text, cx: &mut Context) {
    let text = value.text();
    let scheme = text.split_once("://").is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|char| char.is_ascii_alphanumeric() || "+-.".contains(char))
    });
    // A text with no scheme is read as `http://...`.
    let full = if scheme {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(format!("http://{text}"))
    };
    let passed = !text.starts_with("//")
        && !text.chars().any(char::is_whitespace)
        && url::Url::parse(&full).is_ok_and(|url| {
            ["http", "https", "ftp"].contains(&url.scheme())
                // `ana@example.com` is an email, not a URL with a user.
                && (scheme || (url.username().is_empty() && url.password().is_none()))
                && match url.host() {
                    // `123` and `0x7f.1` are read as addresses: only one written so passes.
                    Some(url::Host::Ipv4(address)) => {
                        written_host(&full).parse::<Ipv4Addr>() == Ok(address)
                    }
                    Some(url::Host::Ipv6(_)) => true,
                    Some(url::Host::Domain(host)) => host == "localhost" || is_domain(host),
                    None => false,
                }
        });

    check(passed, "url", cx);
}

/// The host of a URL as written, as `127.0.0.1` in `http://ana@127.0.0.1:3000/users`.
fn written_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);

    host.split(':').next().unwrap_or_default()
}

/// A UUID, as `50bc9524-c4b3-11ec-9d64-0242ac120002`, of one of the versions or of any.
#[doc(hidden)]
pub fn uuid(value: &impl Text, versions: &[u8], cx: &mut Context) {
    let text = value.text();
    let passed = athenna_common::Is::uuid(text)
        && (versions.is_empty()
            || athenna_common::Uuid::parse_str(text).is_ok_and(|uuid| {
                versions
                    .iter()
                    .any(|version| usize::from(*version) == uuid.get_version_num())
            }));

    if !passed {
        cx.report(
            "uuid",
            (!versions.is_empty()).then(|| json!({ "version": versions })),
        );
    }
}

/// A text that the pattern finds. The pattern runs in linear time.
#[doc(hidden)]
pub fn regex(value: &impl Text, pattern: &Result<Regex, regex::Error>, cx: &mut Context) {
    match pattern {
        Ok(pattern) => check(pattern.is_match(value.text()), "regex", cx),
        // The derive checks the pattern when the project compiles, so this is a bug.
        Err(error) => cx.fail(Exception::new(format!(
            "the pattern of the rule `regex` is not valid: {error}"
        ))),
    }
}

/// The characters that `alpha` and `alpha_numeric` also accept: spaces, dashes and
/// underscores.
fn allowed(char: char, [spaces, dashes, underscores]: [bool; 3]) -> bool {
    (spaces && char.is_whitespace()) || (dashes && char == '-') || (underscores && char == '_')
}

/// Only letters, of any language, and the characters of the options.
#[doc(hidden)]
pub fn alpha(value: &impl Text, options: [bool; 3], cx: &mut Context) {
    let text = value.text();
    let passed = !text.is_empty()
        && text
            .chars()
            .all(|char| char.is_alphabetic() || allowed(char, options));

    check(passed, "alpha", cx);
}

/// Only letters, of any language, numbers and the characters of the options.
#[doc(hidden)]
pub fn alpha_numeric(value: &impl Text, options: [bool; 3], cx: &mut Context) {
    let text = value.text();
    let passed = !text.is_empty()
        && text
            .chars()
            .all(|char| char.is_alphanumeric() || allowed(char, options));

    check(passed, "alpha_numeric", cx);
}

/// Only ASCII characters.
#[doc(hidden)]
pub fn ascii(value: &impl Text, cx: &mut Context) {
    check(value.text().is_ascii(), "ascii", cx);
}

/// An IP address of the version, 4 or 6, or of any version with `0`.
#[doc(hidden)]
pub fn ip_address(value: &impl Text, version: u8, cx: &mut Context) {
    let passed = match value.text().parse::<IpAddr>() {
        Ok(IpAddr::V4(_)) => version != 6,
        Ok(IpAddr::V6(_)) => version != 4,
        Err(_) => false,
    };

    check(passed, "ip_address", cx);
}

/// A color in hex, as `#ff0000`, `#f00` or `ff0000`.
#[doc(hidden)]
pub fn hex_code(value: &impl Text, cx: &mut Context) {
    let text = value.text();
    let digits = text.strip_prefix('#').unwrap_or(text);
    let passed =
        [3, 4, 6, 8].contains(&digits.len()) && digits.chars().all(|char| char.is_ascii_hexdigit());

    check(passed, "hex_code", cx);
}

/// A JSON Web Token: three parts in base64url, split by dots.
#[doc(hidden)]
pub fn jwt(value: &impl Text, cx: &mut Context) {
    let parts: Vec<&str> = value.text().split('.').collect();
    let base64 = |part: &str| {
        part.chars()
            .all(|char| char.is_ascii_alphanumeric() || char == '-' || char == '_')
    };
    let passed = parts.len() == 3
        && !parts[0].is_empty()
        && !parts[1].is_empty()
        && parts.iter().all(|part| base64(part));

    check(passed, "jwt", cx);
}

/// A latitude and a longitude split by a comma, as `-23.55,-46.63`.
#[doc(hidden)]
pub fn coordinates(value: &impl Text, cx: &mut Context) {
    let text = value.text();
    let text = text
        .strip_prefix('(')
        .and_then(|text| text.strip_suffix(')'))
        .unwrap_or(text);
    let degrees = |part: &str, limit: f64| {
        let part = part.trim();

        !part.is_empty()
            && part
                .chars()
                .all(|char| char.is_ascii_digit() || "+-.".contains(char))
            && part
                .parse::<f64>()
                .is_ok_and(|number| number.abs() <= limit)
    };
    let passed = text
        .split_once(',')
        .is_some_and(|(latitude, longitude)| degrees(latitude, 90.0) && degrees(longitude, 180.0));

    check(passed, "coordinates", cx);
}

/// A text that starts with another.
#[doc(hidden)]
pub fn starts_with(value: &impl Text, start: &str, cx: &mut Context) {
    if !value.text().starts_with(start) {
        cx.report("starts_with", Some(json!({ "substring": start })));
    }
}

/// A text that ends with another.
#[doc(hidden)]
pub fn ends_with(value: &impl Text, end: &str, cx: &mut Context) {
    if !value.text().ends_with(end) {
        cx.report("ends_with", Some(json!({ "substring": end })));
    }
}

/// One of the choices.
#[doc(hidden)]
pub fn is_in<T: PartialEq<C>, C>(value: &T, choices: &[C], cx: &mut Context) {
    check(choices.iter().any(|choice| value == choice), "in", cx);
}

/// One of the numbers. Its message shows them.
#[doc(hidden)]
pub fn is_in_numbers<T: PartialEq<C>, C: Serialize>(value: &T, choices: &[C], cx: &mut Context) {
    if !choices.iter().any(|choice| value == choice) {
        let values = serde_json::to_value(choices).unwrap_or(Value::Null);

        cx.report_with(
            "in",
            crate::messages::default("number.in"),
            Some(json!({ "values": values })),
        );
    }
}

/// None of the choices.
#[doc(hidden)]
pub fn not_in<T: PartialEq<C>, C>(value: &T, choices: &[C], cx: &mut Context) {
    check(!choices.iter().any(|choice| value == choice), "not_in", cx);
}

/// Exactly one value.
#[doc(hidden)]
pub fn literal<T: PartialEq<C>, C: Serialize>(value: &T, expected: &C, cx: &mut Context) {
    if value != expected {
        let shown = serde_json::to_value(expected).unwrap_or(Value::Null);

        cx.report("literal", Some(json!({ "expected_value": shown })));
    }
}

/// The same JSON in the field `other`, as `password_confirmation`.
#[doc(hidden)]
pub fn confirmed(value: &Value, other: Option<&Value>, name: &str, cx: &mut Context) {
    if other != Some(value) {
        cx.report("confirmed", Some(json!({ "other_field": name })));
    }
}

/// The same JSON as the field `other`.
#[doc(hidden)]
pub fn same_as(value: &Value, other: Option<&Value>, name: &str, cx: &mut Context) {
    if other != Some(value) {
        cx.report("same_as", Some(json!({ "other_field": name })));
    }
}

/// Another JSON than the field `other`.
#[doc(hidden)]
pub fn not_same_as(value: &Value, other: Option<&Value>, name: &str, cx: &mut Context) {
    if other == Some(value) {
        cx.report("not_same_as", Some(json!({ "other_field": name })));
    }
}

/// At least `min`.
#[doc(hidden)]
pub fn min(value: &impl Number, min: f64, cx: &mut Context) {
    if value.as_f64() < min {
        cx.report("min", Some(json!({ "min": shown(min) })));
    }
}

/// At most `max`.
#[doc(hidden)]
pub fn max(value: &impl Number, max: f64, cx: &mut Context) {
    if value.as_f64() > max {
        cx.report("max", Some(json!({ "max": shown(max) })));
    }
}

/// From `min` to `max`.
#[doc(hidden)]
pub fn range(value: &impl Number, min: f64, max: f64, cx: &mut Context) {
    let number = value.as_f64();

    if number < min || number > max {
        cx.report(
            "range",
            Some(json!({ "min": shown(min), "max": shown(max) })),
        );
    }
}

/// More than zero.
#[doc(hidden)]
pub fn positive(value: &impl Number, cx: &mut Context) {
    check(value.as_f64() > 0.0, "positive", cx);
}

/// Less than zero.
#[doc(hidden)]
pub fn negative(value: &impl Number, cx: &mut Context) {
    check(value.as_f64() < 0.0, "negative", cx);
}

/// From `min` to `max` decimal places.
#[doc(hidden)]
pub fn decimal(value: &impl Number, min: usize, max: usize, cx: &mut Context) {
    let text = value.as_f64().to_string();
    let places = text
        .split_once('.')
        .map_or(0, |(_, decimals)| decimals.len());

    if places < min || places > max {
        let digits = if min == max {
            min.to_string()
        } else {
            format!("{min}-{max}")
        };

        cx.report("decimal", Some(json!({ "digits": digits })));
    }
}

/// A number without decimal places.
#[doc(hidden)]
pub fn without_decimals(value: &impl Number, cx: &mut Context) {
    check(value.as_f64().fract() == 0.0, "without_decimals", cx);
}

/// Read a `bool` with the rule `accepted`: `"on"`, `"1"`, `"yes"`, `"true"`, `true` or `1`.
#[doc(hidden)]
pub fn read_accepted(value: &Value, cx: &mut Context) -> Option<bool> {
    let accepted = match value {
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_u64() == Some(1),
        Value::String(text) => ["on", "1", "yes", "true"].contains(&text.as_str()),
        _ => false,
    };

    if accepted {
        Some(true)
    } else {
        cx.report("accepted", None);
        None
    }
}

/// `true`, as `"on"` of a checkbox.
#[doc(hidden)]
pub fn accepted(value: &bool, cx: &mut Context) {
    check(*value, "accepted", cx);
}

/// A list with at least one item.
#[doc(hidden)]
pub fn not_empty(value: &Size, cx: &mut Context) {
    check(value.length > 0, "not_empty", cx);
}

/// Items that do not repeat, or that do not repeat the field `by` of objects.
#[doc(hidden)]
pub fn distinct(items: &[&Value], by: Option<&str>, cx: &mut Context) {
    // The JSON of each key, so a long list is checked once, without comparing each pair.
    let mut seen = std::collections::HashSet::with_capacity(items.len());
    let repeated = items
        .iter()
        .filter_map(|item| match by {
            Some(by) => item.get(by),
            None => Some(*item),
        })
        .any(|key| !seen.insert(key.to_string()));

    if repeated {
        cx.report("distinct", by.map(|by| json!({ "fields": by })));
    }
}

/// An item that `compact` removes: `null` or an empty text.
#[doc(hidden)]
pub fn is_blank(item: &&Value) -> bool {
    match item {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        _ => false,
    }
}

/// Report a rule for each file that fails it, at its place in a list.
fn each_file(
    value: &impl Files,
    rule: &'static str,
    meta: Option<&Value>,
    passes: impl Fn(&dyn File) -> bool,
    cx: &mut Context,
) {
    for (index, file) in value.each_file() {
        if passes(file) {
            continue;
        }

        if let Some(index) = index {
            cx.push_index(index);
        }

        cx.report(rule, meta.cloned());

        if index.is_some() {
            cx.pop();
        }
    }
}

/// A file received in the data. Its type already tells it, so this rule only says so.
#[doc(hidden)]
pub fn file(value: &impl Files, cx: &mut Context) {
    each_file(value, "file", None, |_| true, cx);
}

/// The types of images that a browser shows. Not SVG, which may have a script.
const IMAGES: &[&str] = &[
    "image/jpeg",
    "image/png",
    "image/gif",
    "image/bmp",
    "image/webp",
];

/// A JPEG, PNG, GIF, BMP or WebP image, from its bytes.
#[doc(hidden)]
pub fn image(value: &impl Files, cx: &mut Context) {
    let passes = |file: &dyn File| {
        file.content_type()
            .is_some_and(|kind| IMAGES.contains(&kind))
    };

    each_file(value, "image", None, passes, cx);
}

/// A file of one of these types, from its bytes: an extension, as `pdf`, or a type, as
/// `video/*`. A text format, as CSV, has nothing in its bytes to tell it, so it fails.
#[doc(hidden)]
pub fn mimes(value: &impl Files, types: &[&str], cx: &mut Context) {
    let meta = json!({ "types": types.join(", ") });
    let passes = |file: &dyn File| {
        let Some(kind) = file.content_type() else {
            return false;
        };

        types
            .iter()
            .any(|allowed| is_of_type(kind, file.extension(), allowed))
    };

    each_file(value, "mimes", Some(&meta), passes, cx);
}

/// Tell if a type, as `image/jpeg` with the extension `jpg`, is the one allowed: a type
/// with `*`, a type, or an extension of the type.
fn is_of_type(kind: &str, extension: Option<&str>, allowed: &str) -> bool {
    let allowed = allowed.trim().to_ascii_lowercase();
    let kind = kind.to_ascii_lowercase();

    if let Some(prefix) = allowed.strip_suffix("/*") {
        return kind.split('/').next() == Some(prefix);
    }

    if allowed.contains('/') {
        return kind == allowed;
    }

    extension.is_some_and(|extension| extension.eq_ignore_ascii_case(&allowed))
        || mime_guess::get_mime_extensions_str(&kind)
            .is_some_and(|extensions| extensions.contains(&allowed.as_str()))
        || mime_guess::from_ext(&allowed)
            .iter()
            .any(|guessed| guessed.essence_str() == kind)
}

/// A file whose name, as the client gave it, ends with one of these extensions. Only the
/// name: it does not tell what the file is.
#[doc(hidden)]
pub fn extensions(value: &impl Files, allowed: &[&str], cx: &mut Context) {
    let meta = json!({ "extensions": allowed.join(", ") });
    let passes = |file: &dyn File| {
        file.client_name()
            .rsplit_once('.')
            .is_some_and(|(_, extension)| {
                allowed.iter().any(|allowed| {
                    allowed
                        .trim_start_matches('.')
                        .eq_ignore_ascii_case(extension)
                })
            })
    };

    each_file(value, "extensions", Some(&meta), passes, cx);
}

/// A file of at least `min` kilobytes, of 1024 bytes.
#[doc(hidden)]
pub fn min_kilobytes(value: &impl Files, min: u64, cx: &mut Context) {
    let meta = json!({ "min": min });

    each_file(
        value,
        "min_kilobytes",
        Some(&meta),
        |file| file.size() >= min.saturating_mul(1024),
        cx,
    );
}

/// A file of at most `max` kilobytes, of 1024 bytes.
#[doc(hidden)]
pub fn max_kilobytes(value: &impl Files, max: u64, cx: &mut Context) {
    let meta = json!({ "max": max });

    each_file(
        value,
        "max_kilobytes",
        Some(&meta),
        |file| file.size() <= max.saturating_mul(1024),
        cx,
    );
}

#[cfg(test)]
mod tests {
    use super::is_of_type;

    #[test]
    fn a_type_is_allowed_by_its_extension_its_type_or_its_family() {
        let allowed = [
            ("image/jpeg", "jpg", "jpeg"),
            ("image/jpeg", "jpg", "jpg"),
            ("image/jpeg", "jpg", "image/*"),
            ("image/jpeg", "jpg", "image/jpeg"),
            ("audio/mpeg", "mp3", "mp3"),
            ("audio/x-wav", "wav", "wav"),
            ("audio/m4a", "m4a", "m4a"),
            ("application/zip", "zip", "zip"),
            ("application/pdf", "pdf", "PDF"),
            (
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                "docx",
                "docx",
            ),
        ];

        for (kind, extension, rule) in allowed {
            assert!(is_of_type(kind, Some(extension), rule), "{kind} is {rule}");
        }

        assert!(!is_of_type("image/png", Some("png"), "jpg"));
        assert!(!is_of_type("image/png", Some("png"), "video/*"));
        assert!(!is_of_type("application/zip", Some("zip"), "docx"));
    }
}
