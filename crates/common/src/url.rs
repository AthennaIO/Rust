//! Helpers for the URLs of files and APIs.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

/// The characters that `encodeURIComponent()` of JavaScript keeps as they are.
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

/// Helpers for the URLs of files and APIs: join a base with a path, and find the path of
/// a URL inside a base.
///
/// # Examples
///
/// ```
/// # use athenna_common::prelude::*;
/// let url = Url::join("https://cdn.example.com/", "/avatars/user 1.png");
///
/// assert_eq!(url, "https://cdn.example.com/avatars/user%201.png");
/// ```
pub struct Url;

impl Url {
    /// Check if the value is a whole URL, with its protocol.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Url::can_parse("https://athenna.io/docs"));
    /// assert!(!Url::can_parse("docs/storage"));
    /// ```
    pub fn can_parse(value: &str) -> bool {
        url::Url::parse(value).is_ok()
    }

    /// Remove the slashes at the start of a path.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Url::normalize_path("/avatars/user.png"), "avatars/user.png");
    /// ```
    pub fn normalize_path(path: &str) -> &str {
        path.trim_start_matches('/')
    }

    /// Encode each part of a path, keeping the `/` between them.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Url::encode_path("avatars/user 1.png"), "avatars/user%201.png");
    /// ```
    pub fn encode_path(path: &str) -> String {
        let parts: Vec<String> = path
            .split('/')
            .map(|part| utf8_percent_encode(part, COMPONENT).to_string())
            .collect();

        parts.join("/")
    }

    /// Decode a path. A path that is not valid stays as it is, as `user%zz.png`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Url::decode_path("avatars/user%201.png"), "avatars/user 1.png");
    /// assert_eq!(Url::decode_path("user%zz.png"), "user%zz.png");
    /// ```
    pub fn decode_path(path: &str) -> String {
        decode(path).unwrap_or_else(|| path.to_string())
    }

    /// Join a base URL with a path, with one `/` between them, and encode the path.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let url = Url::join("https://cdn.example.com/", "/avatars/user 1.png");
    ///
    /// assert_eq!(url, "https://cdn.example.com/avatars/user%201.png");
    /// ```
    pub fn join(base: &str, path: &str) -> String {
        let base = base.trim_end_matches('/');

        format!("{base}/{}", Self::encode_path(Self::normalize_path(path)))
    }

    /// The decoded path of a URL inside a base, without its query. `None` when the URL is
    /// not inside the base, as in another site.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let base = "https://cdn.example.com/files";
    ///
    /// assert_eq!(
    ///     Url::path_from_base("https://cdn.example.com/files/a%20b.png?w=1", base),
    ///     Some("a b.png".to_string())
    /// );
    /// assert_eq!(Url::path_from_base("https://other.example.com/files/a.png", base), None);
    /// ```
    pub fn path_from_base(url: &str, base: &str) -> Option<String> {
        let url = url::Url::parse(url).ok()?;
        let base = url::Url::parse(base).ok()?;

        // As in JavaScript, two URLs without an origin, such as `file:`, have the same one.
        if url.origin().ascii_serialization() != base.origin().ascii_serialization() {
            return None;
        }

        let prefix = base.path().trim_end_matches('/');
        let path = url.path().strip_prefix(prefix)?.strip_prefix('/')?;

        match path {
            "" => None,
            path => Some(Self::decode_path(path)),
        }
    }
}

/// Decode as `decodeURIComponent()` of JavaScript: `None` when a `%` is not followed by
/// two hexadecimal digits, or when the bytes are not valid UTF-8.
pub(crate) fn decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let valid = bytes.iter().enumerate().all(|(index, &byte)| {
        byte != b'%'
            || bytes
                .get(index + 1..index + 3)
                .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
    });

    if !valid {
        return None;
    }

    percent_encoding::percent_decode_str(text)
        .decode_utf8()
        .ok()
        .map(String::from)
}
