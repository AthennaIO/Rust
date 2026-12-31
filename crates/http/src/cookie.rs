//! The cookies of a request and of its answer, encrypted with a key of their own.

use std::fmt::{self, Debug, Formatter};
use std::time::{Duration, SystemTime};

use athenna_common::{Exception, Result};
use athenna_config::{App, Config};
use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use serde::{Deserialize, Serialize};

use crate::config::HttpConfig;

/// The text of HKDF of the key of the cookies.
const INFO: &str = "athenna:http:v1:cookie";

/// The most that browsers keep of the name and the value of a cookie.
pub(crate) const MAX_BYTES: usize = 4096;

/// The most that browsers keep a cookie, 400 days.
const FOREVER: Duration = Duration::from_secs(400 * 24 * 60 * 60);

/// What a plain value encodes, so it is never taken as the end of the cookie.
const VALUE: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b',')
    .add(b';')
    .add(b'\\')
    .add(b'%');

/// When the browser sends a cookie with the requests that other sites start, the
/// attribute `SameSite`.
///
/// # Examples
///
/// ```
/// use athenna_http::prelude::*;
///
/// let cookie = Cookie::new("embed", "1").same_site(SameSite::None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SameSite {
    /// With the links of other sites, never with their forms or their scripts.
    #[default]
    Lax,
    /// Only with the requests of the application itself.
    Strict,
    /// With every request, so it needs `Secure`, which it always has.
    None,
}

impl SameSite {
    fn as_str(self) -> &'static str {
        match self {
            Self::Lax => "Lax",
            Self::Strict => "Strict",
            Self::None => "None",
        }
    }
}

/// A cookie that the answer gives to the browser, with its attributes.
///
/// What it does not set comes from `http.cookies`: the path `/`, `HttpOnly`, `SameSite=Lax`,
/// and `Secure` when `APP_URL` is `https`. Without a time, it lasts until the browser
/// closes. A pair `(name, value)` is a cookie too.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn update(ctx: Context) -> Result<Response> {
///     ctx.response
///         .cookie(Cookie::new("theme", "dark").max_age(30.days()))
///         .cookie(("tour", "done"));
///
///     ctx.response.send("Saved")
/// }
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct Cookie {
    name: String,
    value: String,
    max_age: Option<Duration>,
    expires: Option<SystemTime>,
    path: Option<String>,
    domain: Option<String>,
    secure: Option<bool>,
    http_only: Option<bool>,
    same_site: Option<SameSite>,
    /// A cookie that tells the browser to delete it.
    removed: bool,
}

impl Debug for Cookie {
    /// The name and the attributes, never the value, which may be a secret.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Cookie")
            .field("name", &self.name)
            .field("max_age", &self.max_age)
            .field("path", &self.path)
            .field("domain", &self.domain)
            .finish_non_exhaustive()
    }
}

impl Cookie {
    /// A cookie with its name and its value.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let cookie = Cookie::new("theme", "dark");
    ///
    /// assert_eq!(cookie.name(), "theme");
    /// ```
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            max_age: None,
            expires: None,
            path: None,
            domain: None,
            secure: None,
            http_only: None,
            same_site: None,
            removed: false,
        }
    }

    /// The name of the cookie.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(Cookie::new("theme", "dark").name(), "theme");
    /// ```
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The value of the cookie, before it is encrypted.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(Cookie::new("theme", "dark").value(), "dark");
    /// ```
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Keep the cookie for this long, `Max-Age`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let cookie = Cookie::new("theme", "dark").max_age(30.days());
    /// ```
    pub fn max_age(mut self, span: Duration) -> Self {
        self.max_age = Some(span);
        self
    }

    /// Keep the cookie until a time, `Expires`.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::SystemTime;
    ///
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let cookie = Cookie::new("promo", "on").expires(SystemTime::now() + 2.hours());
    /// ```
    pub fn expires(mut self, time: SystemTime) -> Self {
        self.expires = Some(time);
        self
    }

    /// Keep the cookie for 400 days, the longest that browsers allow.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let cookie = Cookie::new("cookie_consent", "accepted").forever();
    /// ```
    pub fn forever(self) -> Self {
        self.max_age(FOREVER)
    }

    /// The paths that receive the cookie, `Path`, as `/admin`. Without it, the path of
    /// `http.cookies`, `/`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let cookie = Cookie::new("tab", "orders").path("/admin");
    /// ```
    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// The domain that receives the cookie, `Domain`, as `example.com` for its subdomains
    /// too. Without it, the domain of `http.cookies`, or only the host of the request.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let cookie = Cookie::new("region", "south").domain("example.com");
    /// ```
    pub fn domain(mut self, domain: impl Into<String>) -> Self {
        self.domain = Some(domain.into());
        self
    }

    /// Send the cookie only over HTTPS, `Secure`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let cookie = Cookie::new("theme", "dark").secure(true);
    /// ```
    pub fn secure(mut self, secure: bool) -> Self {
        self.secure = Some(secure);
        self
    }

    /// Hide the cookie from the JavaScript of the page, `HttpOnly`, as every cookie is by
    /// default. A cookie that a script reads also needs its name in `http.cookies.plain`,
    /// so it is not encrypted.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let cookie = Cookie::new("theme", "dark").http_only(false);
    /// ```
    pub fn http_only(mut self, http_only: bool) -> Self {
        self.http_only = Some(http_only);
        self
    }

    /// When the browser sends the cookie with the requests of other sites, `SameSite`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let cookie = Cookie::new("embed", "1").same_site(SameSite::None);
    /// ```
    pub fn same_site(mut self, same_site: SameSite) -> Self {
        self.same_site = Some(same_site);
        self
    }

    /// The same cookie, as one that tells the browser to delete it.
    pub(crate) fn removed(mut self) -> Self {
        self.value = String::new();
        self.removed = true;
        self
    }

    /// The `Set-Cookie` of the cookie, with its value encrypted unless its name is in
    /// `http.cookies.plain`, and its name, path and domain, to replace another one.
    pub(crate) fn written(&self) -> Result<Written> {
        if !is_name(&self.name) {
            return Err(Exception::new(format!(
                "`{}` cannot be the name of a cookie.",
                self.name
            )));
        }

        let config = Config::get::<HttpConfig>();
        let defaults = &config.cookies;
        let path = self.path.clone().unwrap_or_else(|| defaults.path.clone());
        let domain = self.domain.clone().or_else(|| defaults.domain.clone());

        for (attribute, value) in [("path", Some(&path)), ("domain", domain.as_ref())] {
            if value.is_some_and(|value| !is_attribute(value)) {
                return Err(Exception::new(format!(
                    "The {attribute} of the cookie `{}` is not valid.",
                    self.name
                )));
            }
        }

        let now = SystemTime::now();
        let lasts = match (self.removed, self.max_age, self.expires) {
            (true, ..) => Some(Duration::ZERO),
            (false, Some(span), _) => Some(span),
            (false, None, Some(time)) => Some(time.duration_since(now).unwrap_or_default()),
            (false, None, None) => None,
        };
        let value = match self.removed {
            true => String::new(),
            false => encode(&self.name, &self.value, lasts)?,
        };
        let same_site = self.same_site.unwrap_or(defaults.same_site);
        let secure = self.secure.unwrap_or_else(|| {
            defaults
                .secure
                .unwrap_or_else(|| Config::get::<App>().url.starts_with("https://"))
        }) || same_site == SameSite::None;
        let mut header = format!("{}={value}", self.name);

        if header.len() > MAX_BYTES {
            return Err(Exception::new(format!(
                "The cookie `{}` has more than {MAX_BYTES} bytes, which browsers ignore.",
                self.name
            ))
            .code("E_COOKIE_TOO_BIG"));
        }

        if let Some(lasts) = lasts {
            let at = now.checked_add(lasts).unwrap_or(now);

            header.push_str(&format!(
                "; Max-Age={}; Expires={}",
                lasts.as_secs(),
                httpdate::fmt_http_date(if self.removed {
                    SystemTime::UNIX_EPOCH
                } else {
                    at
                })
            ));
        }

        header.push_str(&format!("; Path={path}"));

        if let Some(domain) = &domain {
            header.push_str(&format!("; Domain={domain}"));
        }

        if secure {
            header.push_str("; Secure");
        }

        if self.http_only.unwrap_or(defaults.http_only) {
            header.push_str("; HttpOnly");
        }

        header.push_str(&format!("; SameSite={}", same_site.as_str()));

        Ok(Written {
            name: self.name.clone(),
            path,
            domain,
            header,
        })
    }
}

impl<N: Into<String>, V: Into<String>> From<(N, V)> for Cookie {
    fn from((name, value): (N, V)) -> Self {
        Self::new(name, value)
    }
}

impl From<&str> for Cookie {
    /// A cookie with only its name, as for `ctx.response.without_cookie("tour")`.
    fn from(name: &str) -> Self {
        Self::new(name, "")
    }
}

impl From<String> for Cookie {
    /// A cookie with only its name, as for `ctx.response.without_cookie("tour")`.
    fn from(name: String) -> Self {
        Self::new(name, "")
    }
}

/// A `Set-Cookie`, with what tells two cookies apart.
pub(crate) struct Written {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) domain: Option<String>,
    pub(crate) header: String,
}

impl Written {
    /// Tell if a `Set-Cookie` already written is this cookie, with the same name, path
    /// and domain, so this one takes its place.
    pub(crate) fn replaces(&self, header: &str) -> bool {
        let mut parts = header.split(';').map(str::trim);
        let name = parts
            .next()
            .and_then(|pair| pair.split_once('='))
            .map(|(name, _)| name.trim());
        let mut path = None;
        let mut domain = None;

        for part in parts {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));

            if key.eq_ignore_ascii_case("path") {
                path = Some(value);
            } else if key.eq_ignore_ascii_case("domain") {
                domain = Some(value);
            }
        }

        name == Some(self.name.as_str())
            && path.unwrap_or("/") == self.path
            && domain.map(|domain| domain.trim_start_matches('.').to_ascii_lowercase())
                == self
                    .domain
                    .as_ref()
                    .map(|domain| domain.trim_start_matches('.').to_ascii_lowercase())
    }
}

/// Tell if a name is not encrypted, as one in `http.cookies.plain`.
fn is_plain(name: &str) -> bool {
    Config::get::<HttpConfig>()
        .cookies
        .plain
        .iter()
        .any(|plain| plain == name)
}

/// The value written in the cookie: encrypted with its name, so it never passes for
/// another cookie, and lasting as long as the cookie.
pub(crate) fn encode(name: &str, value: &str, lasts: Option<Duration>) -> Result<String> {
    if is_plain(name) {
        return Ok(utf8_percent_encode(value, VALUE).to_string());
    }

    athenna_crypt::framework::seal(INFO, name.as_bytes(), lasts, value.as_bytes())
        .map_err(Exception::from)
}

/// The value of a cookie that the browser sent: decrypted, or `None` when it was changed,
/// expired or came from another key. A plain one is decoded.
pub(crate) fn decode(name: &str, value: &str) -> Option<String> {
    if is_plain(name) {
        return Some(
            percent_decode_str(value)
                .decode_utf8()
                .map_or_else(|_| value.to_string(), |text| text.into_owned()),
        );
    }

    athenna_crypt::framework::open(INFO, name.as_bytes(), value)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
}

/// The pairs of the header `Cookie`, in order, with the quotes of a value removed.
pub(crate) fn pairs(header: &str) -> impl Iterator<Item = (&str, &str)> {
    header.split(';').filter_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .unwrap_or(value);

        Some((name.trim(), value))
    })
}

/// A token of HTTP, as the name of a cookie must be.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !b"()<>@,;:\\\"/[]?={}".contains(&byte))
}

/// A path or a domain that never ends the attribute.
fn is_attribute(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| (byte.is_ascii_graphic() || byte == b' ') && byte != b';')
}

#[cfg(test)]
mod tests {
    use super::{is_name, pairs};

    #[test]
    fn the_header_cookie_is_read_in_pairs() {
        let read: Vec<(&str, &str)> = pairs("theme=dark; tour=\"done\";empty=; bad").collect();

        assert_eq!(read, [("theme", "dark"), ("tour", "done"), ("empty", "")]);
    }

    #[test]
    fn a_name_is_a_token() {
        assert!(is_name("XSRF-TOKEN"));
        assert!(is_name("athenna_session"));
        assert!(!is_name(""));
        assert!(!is_name("a b"));
        assert!(!is_name("a;b"));
        assert!(!is_name("a=b"));
    }
}
