//! The headers of security of each answer, in `http.helmet`, and the ones of a route.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use athenna_config::Section;
use http::header::{CONTENT_TYPE, Entry};
use http::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};

use crate::config::{HttpConfig, HttpHelmet};

/// A `Content-Security-Policy`: where the page may load scripts, styles, images and the
/// rest from.
///
/// `Csp::new()` has the directives of a strict page, and each method changes one of
/// them. In the configuration, `directives` has the names of the directives, as
/// `script-src`.
///
/// # Examples
///
/// ```
/// use athenna_http::prelude::*;
///
/// let csp = Csp::new()
///     .script_src(["'self'", "https://cdn.example.com"])
///     .img_src(["'self'", "data:", "https://images.example.com"]);
///
/// assert_eq!(csp.value(), Some(csp.to_string()));
/// assert!(csp.to_string().contains("script-src 'self' https://cdn.example.com"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Csp {
    /// Start from the directives of a strict page: `default-src 'self'` and the others of
    /// [`Csp::new()`]. Without it, only the ones of `directives`.
    pub use_defaults: bool,

    /// The directives, by name, as `script-src`, with their values, as `'self'`. A
    /// directive here takes the place of the default one of the same name.
    pub directives: BTreeMap<String, Vec<String>>,

    /// Send `Content-Security-Policy-Report-Only`: the browser reports what the policy
    /// would block, and blocks nothing.
    pub report_only: bool,
}

impl Default for Csp {
    /// The same as [`Csp::new()`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(Csp::default(), Csp::new());
    /// ```
    fn default() -> Self {
        Self::new()
    }
}

/// The directives of `Csp::new()`.
const DEFAULT_DIRECTIVES: [(&str, &[&str]); 11] = [
    ("default-src", &["'self'"]),
    ("base-uri", &["'self'"]),
    ("font-src", &["'self'", "https:", "data:"]),
    ("form-action", &["'self'"]),
    ("frame-ancestors", &["'self'"]),
    ("img-src", &["'self'", "data:"]),
    ("object-src", &["'none'"]),
    ("script-src", &["'self'"]),
    ("script-src-attr", &["'none'"]),
    ("style-src", &["'self'", "https:", "'unsafe-inline'"]),
    ("upgrade-insecure-requests", &[]),
];

macro_rules! directives {
    ($($method:ident => $name:literal),* $(,)?) => {
        $(
            #[doc = concat!("Change the values of `", $name, "`.")]
            ///
            /// # Examples
            ///
            /// ```
            /// use athenna_http::prelude::*;
            ///
            #[doc = concat!("let csp = Csp::new().", stringify!($method), "([\"'self'\", \"https://example.com\"]);")]
            ///
            #[doc = concat!("assert!(csp.to_string().contains(\"", $name, " 'self' https://example.com\"));")]
            /// ```
            #[must_use]
            pub fn $method<T: Into<String>>(self, values: impl IntoIterator<Item = T>) -> Self {
                self.directive($name, values)
            }
        )*
    };
}

impl Csp {
    /// The directives of a strict page: the page, its scripts, its styles, its images and
    /// its fonts come from the site itself, plus styles and fonts of `https:`, images of
    /// `data:`, no `<object>`, and no other site may show it in a frame.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert!(Csp::new().to_string().starts_with("default-src 'self';"));
    /// ```
    pub fn new() -> Self {
        Self {
            use_defaults: true,
            directives: BTreeMap::new(),
            report_only: false,
        }
    }

    /// A policy with only the directives given after it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let csp = Csp::empty().default_src(["'self'", "data:", "*.example.com"]);
    ///
    /// assert_eq!(csp.to_string(), "default-src 'self' data: *.example.com");
    /// ```
    pub fn empty() -> Self {
        Self {
            use_defaults: false,
            ..Self::new()
        }
    }

    /// Change the values of a directive, as `connect-src`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let csp = Csp::new().directive("connect-src", ["'self'", "wss://example.com"]);
    ///
    /// assert!(csp.to_string().contains("connect-src 'self' wss://example.com"));
    /// ```
    #[must_use]
    pub fn directive<T: Into<String>>(
        mut self,
        name: &str,
        values: impl IntoIterator<Item = T>,
    ) -> Self {
        self.directives.insert(
            name.to_string(),
            values.into_iter().map(Into::into).collect(),
        );
        self
    }

    /// Only report what the policy would block, with `Content-Security-Policy-Report-Only`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert!(Csp::new().report_only().report_only);
    /// ```
    #[must_use]
    pub fn report_only(mut self) -> Self {
        self.report_only = true;
        self
    }

    directives! {
        default_src => "default-src",
        script_src => "script-src",
        style_src => "style-src",
        img_src => "img-src",
        font_src => "font-src",
        connect_src => "connect-src",
        frame_src => "frame-src",
        frame_ancestors => "frame-ancestors",
        media_src => "media-src",
        worker_src => "worker-src",
        form_action => "form-action",
    }

    /// The value of the header, or `None` when the policy has no directive.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(Csp::empty().value(), None);
    /// ```
    pub fn value(&self) -> Option<String> {
        self.with_nonce(None)
    }

    /// The value of the header, with a nonce in `script-src` and `style-src`.
    fn with_nonce(&self, nonce: Option<&CspNonce>) -> Option<String> {
        let mut directives: Vec<(String, Vec<String>)> = Vec::new();

        if self.use_defaults {
            for (name, values) in DEFAULT_DIRECTIVES {
                directives.push((
                    name.to_string(),
                    values.iter().map(ToString::to_string).collect(),
                ));
            }
        }

        for (name, values) in &self.directives {
            match directives.iter_mut().find(|(each, _)| each == name) {
                Some((_, each)) => each.clone_from(values),
                None => directives.push((name.clone(), values.clone())),
            }
        }

        if let Some(nonce) = nonce {
            for (name, nonce) in [("script-src", &nonce.script), ("style-src", &nonce.style)] {
                let value = format!("'nonce-{nonce}'");

                match directives.iter_mut().find(|(each, _)| each == name) {
                    Some((_, values)) => values.push(value),
                    None => directives.push((name.to_string(), vec![value])),
                }
            }
        }

        if directives.is_empty() {
            return None;
        }

        Some(
            directives
                .iter()
                .map(|(name, values)| {
                    if values.is_empty() {
                        name.clone()
                    } else {
                        format!("{name} {}", values.join(" "))
                    }
                })
                .collect::<Vec<String>>()
                .join("; "),
        )
    }
}

impl std::fmt::Display for Csp {
    /// The value of the header.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.value().unwrap_or_default())
    }
}

/// The nonces of an answer, for the `<script>` and `<style>` written inside a page. The
/// `Content-Security-Policy` of the answer allows them.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn home(ctx: Context) -> Result<Response> {
///     let nonce = ctx.response.csp_nonce();
///
///     ctx.response.html(format!(r#"<script nonce="{}">start()</script>"#, nonce.script))
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CspNonce {
    /// The nonce of the scripts.
    pub script: String,
    /// The nonce of the styles.
    pub style: String,
}

impl CspNonce {
    /// Two new nonces, of 122 random bits each.
    pub(crate) fn generate() -> Self {
        Self {
            script: uuid::Uuid::new_v4().simple().to_string(),
            style: uuid::Uuid::new_v4().simple().to_string(),
        }
    }
}

/// A text or `None`, the value of a header of [`Helmet`], where `None` turns it off.
///
/// # Examples
///
/// ```
/// use athenna_http::prelude::*;
///
/// let helmet = Helmet::new().x_frame_options("DENY").referrer_policy(None);
/// ```
pub trait HelmetValue {
    /// The value, or `None` to send no header.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!("DENY".into_header(), Some("DENY".to_string()));
    /// assert_eq!(None::<&str>.into_header(), None);
    /// ```
    fn into_header(self) -> Option<String>;
}

impl HelmetValue for &str {
    fn into_header(self) -> Option<String> {
        Some(self.to_string())
    }
}

impl HelmetValue for String {
    fn into_header(self) -> Option<String> {
        Some(self)
    }
}

impl HelmetValue for Option<&str> {
    fn into_header(self) -> Option<String> {
        self.map(ToString::to_string)
    }
}

/// The headers of security of a route, a group, a resource or an answer, over the ones of
/// `http.helmet`. What it does not change comes from `http.helmet`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// // A page that other sites may show in a frame.
/// Route::get("/widget", async |ctx: Context| ctx.response.html("<p>Hi</p>"))
///     .helmet(Helmet::new().x_frame_options(None).content_security_policy(
///         Csp::new().frame_ancestors(["https://*.example.com"]),
///     ));
///
/// // A route without them.
/// Route::get("/legacy", async |ctx: Context| ctx.response.send(json!({}))).helmet(Helmet::off());
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Helmet {
    pub(crate) off: Option<bool>,
    pub(crate) content_security_policy: Option<Option<Csp>>,
    pub(crate) enable_csp_nonces: Option<bool>,
    pub(crate) values: BTreeMap<&'static str, Option<String>>,
}

macro_rules! headers {
    ($($method:ident => $header:literal),* $(,)?) => {
        $(
            #[doc = concat!("Change `", $header, "`, or turn it off with `None`.")]
            ///
            /// # Examples
            ///
            /// ```
            /// use athenna_http::prelude::*;
            ///
            #[doc = concat!("let helmet = Helmet::new().", stringify!($method), "(None);")]
            /// ```
            #[must_use]
            pub fn $method(mut self, value: impl HelmetValue) -> Self {
                self.values.insert($header, value.into_header());
                self
            }
        )*
    };
}

impl Helmet {
    /// Change nothing yet: each method after it changes one header.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let helmet = Helmet::new().x_frame_options("DENY");
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Send none of the headers of `http.helmet`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/legacy", async |ctx: Context| ctx.response.send(json!({}))).helmet(Helmet::off());
    /// ```
    pub fn off() -> Self {
        Self {
            off: Some(true),
            ..Self::default()
        }
    }

    /// Change the `Content-Security-Policy`, or turn it off with `None`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let helmet = Helmet::new().content_security_policy(Csp::new().script_src(["'self'", "https://cdn.example.com"]));
    /// let without = Helmet::new().content_security_policy(None);
    /// ```
    #[must_use]
    pub fn content_security_policy(mut self, csp: impl Into<Option<Csp>>) -> Self {
        self.content_security_policy = Some(csp.into());
        self
    }

    /// Put a new nonce of each answer in the `Content-Security-Policy`, as
    /// `ctx.response.csp_nonce()` gives it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let helmet = Helmet::new().enable_csp_nonces(true);
    /// ```
    #[must_use]
    pub fn enable_csp_nonces(mut self, enabled: bool) -> Self {
        self.enable_csp_nonces = Some(enabled);
        self
    }

    headers! {
        cross_origin_embedder_policy => "cross-origin-embedder-policy",
        cross_origin_opener_policy => "cross-origin-opener-policy",
        cross_origin_resource_policy => "cross-origin-resource-policy",
        origin_agent_cluster => "origin-agent-cluster",
        referrer_policy => "referrer-policy",
        strict_transport_security => "strict-transport-security",
        x_content_type_options => "x-content-type-options",
        x_dns_prefetch_control => "x-dns-prefetch-control",
        x_download_options => "x-download-options",
        x_frame_options => "x-frame-options",
        x_permitted_cross_domain_policies => "x-permitted-cross-domain-policies",
        x_xss_protection => "x-xss-protection",
    }

    /// Tell if the route or its answer asks for nonces, over `http.helmet`.
    pub(crate) fn has_own_nonces(&self) -> bool {
        self.enable_csp_nonces == Some(true)
    }

    /// Take what this one does not change from another one, as a route from its group.
    pub(crate) fn inherit(&mut self, other: &Helmet) {
        self.off = self.off.or(other.off);
        self.enable_csp_nonces = self.enable_csp_nonces.or(other.enable_csp_nonces);

        if self.content_security_policy.is_none() {
            self.content_security_policy
                .clone_from(&other.content_security_policy);
        }

        for (name, value) in &other.values {
            self.values.entry(name).or_insert_with(|| value.clone());
        }
    }
}

/// The headers that protect an answer that is not a page too.
const OF_ANY_ANSWER: [&str; 3] = [
    "cross-origin-resource-policy",
    "strict-transport-security",
    "x-content-type-options",
];

/// Tell if the `Content-Type` of an answer is JSON, as `application/json` and
/// `application/problem+json`.
fn is_json(headers: &HeaderMap) -> bool {
    let mut types = headers.get_all(CONTENT_TYPE).iter();
    let (Some(value), None) = (types.next(), types.next()) else {
        return false;
    };
    let value = value.as_bytes();

    // The one that `ctx.response.send()` writes.
    if value == b"application/json; charset=utf-8" {
        return true;
    }

    let end = value
        .iter()
        .position(|&byte| byte == b';')
        .unwrap_or(value.len());
    let kind = value[..end].trim_ascii();

    kind.eq_ignore_ascii_case(b"application/json")
        || kind
            .last_chunk::<5>()
            .is_some_and(|end| end.eq_ignore_ascii_case(b"+json"))
}

impl HttpHelmet {
    /// The value of each header, with the changes of a route. Without `page`, the ones that
    /// only protect a page are not here, unless the route sets them.
    fn headers(&self, route: Option<&Helmet>, page: bool) -> Vec<(&'static str, Option<String>)> {
        let own = |name: &'static str, value: &Option<String>| {
            let value = route
                .and_then(|route| route.values.get(name).cloned())
                .unwrap_or_else(|| {
                    (page || OF_ANY_ANSWER.contains(&name))
                        .then(|| value.clone())
                        .flatten()
                });

            (name, value)
        };

        vec![
            own(
                "cross-origin-embedder-policy",
                &self.cross_origin_embedder_policy,
            ),
            own(
                "cross-origin-opener-policy",
                &self.cross_origin_opener_policy,
            ),
            own(
                "cross-origin-resource-policy",
                &self.cross_origin_resource_policy,
            ),
            own("origin-agent-cluster", &self.origin_agent_cluster),
            own("referrer-policy", &self.referrer_policy),
            own("strict-transport-security", &self.strict_transport_security),
            own("x-content-type-options", &self.x_content_type_options),
            own("x-dns-prefetch-control", &self.x_dns_prefetch_control),
            own("x-download-options", &self.x_download_options),
            own("x-frame-options", &self.x_frame_options),
            own(
                "x-permitted-cross-domain-policies",
                &self.x_permitted_cross_domain_policies,
            ),
            own("x-xss-protection", &self.x_xss_protection),
        ]
    }

    /// Tell if an answer has the headers that only protect a page: any but a JSON, which a
    /// browser never runs or draws as one.
    pub(crate) fn is_page(&self, headers: &HeaderMap) -> bool {
        self.all_answers || !is_json(headers)
    }

    /// Tell if an answer has nonces in its policy.
    pub(crate) fn nonces(&self, route: Option<&Helmet>) -> bool {
        route
            .and_then(|route| route.enable_csp_nonces)
            .unwrap_or(self.enable_csp_nonces)
    }
}

/// The headers of a configuration, in the order that they are written.
struct Ready {
    config: Section<HttpConfig>,
    values: Vec<(HeaderName, HeaderValue)>,
    /// All the headers of an answer with only a JSON: its type, these, and the id of the
    /// request at the end, which changes.
    json: Option<HeaderMap>,
}

/// The type of the JSON that `ctx.response.send()` writes.
pub(crate) const JSON: &str = "application/json; charset=utf-8";

impl Ready {
    fn of(config: &Section<HttpConfig>, page: bool, id: Option<HeaderName>) -> Self {
        let mut map = HeaderMap::new();

        write_kind(&mut map, &config.helmet, None, None, page);

        let values: Vec<_> = map
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let json = id.filter(|_| !page).and_then(|id| {
            let mut all = HeaderMap::with_capacity(values.len() + 2);

            all.append(CONTENT_TYPE, HeaderValue::from_static(JSON));

            for (name, value) in &values {
                all.append(name.clone(), value.clone());
            }

            let is_new = !all.contains_key(&id);

            all.append(id, HeaderValue::from_static(""));
            is_new.then_some(all)
        });

        Self {
            config: config.clone(),
            values,
            json,
        }
    }
}

thread_local! {
    /// The headers of `http.helmet`, ready to copy, and the configuration they came from: the
    /// ones of a JSON, then the ones of the others. Most answers have only these, and writing
    /// them again took a fifth of each request.
    static READY: RefCell<[Option<Ready>; 2]> = const { RefCell::new([None, None]) };
}

thread_local! {
    /// The map of the last request, empty, for the next answer to fill. hyper does the same
    /// with the one of the answer, so most requests make no map.
    static SPARE: Cell<HeaderMap> = Cell::new(HeaderMap::new());
}

/// The most headers that a map has room for to be kept, so one with many does not stay.
const MAX_SPARE: usize = 48;

/// An empty map, with the room of a request that ended when there is one.
pub(crate) fn spare() -> HeaderMap {
    SPARE.try_with(Cell::take).unwrap_or_default()
}

/// Keep the map of a request that ended, without its headers.
pub(crate) fn keep_spare(mut map: HeaderMap) {
    if map.capacity() == 0 || map.capacity() > MAX_SPARE {
        return;
    }

    map.clear();

    // Without the list, as while the thread ends, the map goes away.
    let _ = SPARE.try_with(|spare| spare.set(map));
}

/// Write the headers of `http.helmet`, for an answer whose route changes none of them.
pub(crate) fn write_default(headers: &mut HeaderMap, config: &Section<HttpConfig>) {
    let page = config.helmet.is_page(headers);

    with_ready(config, page, |ready| {
        for (name, value) in &ready.values {
            // One that the answer already has stays.
            if let Ok(Entry::Vacant(place)) = headers.try_entry(name) {
                place.insert(value.clone());
            }
        }
    });
}

/// Write the headers of security and the id of the request at once, when the answer has only
/// the type of a JSON, as most. It tells if it did.
pub(crate) fn write_json(headers: &mut HeaderMap, config: &Section<HttpConfig>, id: &[u8]) -> bool {
    let is_json = headers.len() == 1
        && headers
            .iter()
            .all(|(name, value)| name == CONTENT_TYPE && value == JSON);

    if !is_json || config.helmet.all_answers {
        return false;
    }

    let all = with_ready(config, false, |ready| {
        let mut all = ready.json.clone()?;

        *all.values_mut().last()? = HeaderValue::from_bytes(id).ok()?;

        Some(all)
    });
    let Some(all) = all else {
        return false;
    };

    keep_spare(std::mem::replace(headers, all));

    true
}

/// Use the headers of a configuration, made again when it is another one.
fn with_ready<T>(config: &Section<HttpConfig>, page: bool, run: impl FnOnce(&Ready) -> T) -> T {
    READY.with_borrow_mut(|ready| {
        let ready = &mut ready[usize::from(page)];
        // `Config::set()` makes another section. The one here is alive, so no other has its
        // address.
        let is_same = ready
            .as_ref()
            .is_some_and(|ready| std::ptr::eq::<HttpConfig>(&*ready.config, &**config));

        if !is_same {
            *ready = None;
        }

        run(ready.get_or_insert_with(|| {
            let request_id = &config.request_id;
            let id = request_id
                .echo
                .then(|| HeaderName::from_bytes(request_id.header.as_bytes()).ok())
                .flatten();

            Ready::of(config, page, id)
        }))
    })
}

/// Write the headers of security on an answer. A header that the answer already has stays.
pub(crate) fn write(
    headers: &mut HeaderMap,
    config: &HttpHelmet,
    route: Option<&Helmet>,
    nonce: Option<&CspNonce>,
) {
    let page = config.is_page(headers);

    write_kind(headers, config, route, nonce, page);
}

/// Write the headers of a page, or the ones of a JSON.
fn write_kind(
    headers: &mut HeaderMap,
    config: &HttpHelmet,
    route: Option<&Helmet>,
    nonce: Option<&CspNonce>,
    page: bool,
) {
    if !config.enabled || route.and_then(|route| route.off) == Some(true) {
        return;
    }

    for (name, value) in config.headers(route, page) {
        insert(headers, name, value.as_deref());
    }

    let csp = route
        .and_then(|route| route.content_security_policy.clone())
        .unwrap_or_else(|| {
            // Whoever asked for a nonce needs the policy that allows it.
            (page || nonce.is_some())
                .then(|| config.content_security_policy.clone())
                .flatten()
        });

    if let Some(csp) = csp {
        let name = if csp.report_only {
            "content-security-policy-report-only"
        } else {
            "content-security-policy"
        };

        insert(headers, name, csp.with_nonce(nonce).as_deref());
    }
}

fn insert(headers: &mut HeaderMap, name: &'static str, value: Option<&str>) {
    let name = HeaderName::from_static(name);

    if headers.contains_key(&name) {
        return;
    }

    if let Some(value) = value.and_then(|value| HeaderValue::from_str(value).ok()) {
        headers.insert(name, value);
    }
}

#[cfg(test)]
mod tests {
    use super::Csp;

    #[test]
    fn the_default_policy_is_the_one_of_a_strict_page() {
        assert_eq!(
            Csp::new().to_string(),
            "default-src 'self'; base-uri 'self'; font-src 'self' https: data:; form-action 'self'; frame-ancestors 'self'; img-src 'self' data:; object-src 'none'; script-src 'self'; script-src-attr 'none'; style-src 'self' https: 'unsafe-inline'; upgrade-insecure-requests"
        );
    }

    #[test]
    fn a_directive_takes_the_place_of_the_default_one() {
        let csp = Csp::new().script_src(["'self'", "https://cdn.example.com"]);

        assert!(
            csp.to_string()
                .contains("; script-src 'self' https://cdn.example.com;")
        );
        assert_eq!(csp.to_string().matches("script-src ").count(), 1);
    }
}
