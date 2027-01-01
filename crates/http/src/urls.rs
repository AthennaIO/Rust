//! The URLs of the named routes, signed or not, and the check of a signed one.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use athenna_common::{Exception, Result, Value};
use athenna_config::{App, Config};
use athenna_crypt::framework::SignedUrlError;
use percent_encoding::{AsciiSet, CONTROLS, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Serialize;
use serde_json::Map;

use crate::config::HttpConfig;
use crate::context::Context;
use crate::exceptions::ForbiddenException;
use crate::middleware::Middleware;
use crate::request::Request;

/// The key of the signatures, derived from `APP_KEY`.
const INFO: &str = "athenna:http:v1:signed-url";

/// The parameter with the random text of a URL that works once. The signature covers it, so
/// nobody takes it out.
const ONCE: &str = "once";

/// How much the clocks of two servers may differ.
#[cfg(feature = "cache")]
const CLOCKS: Duration = Duration::from_secs(60);

/// What a parameter of a path encodes: what would end it, as `/`, `?` and `#`, or change
/// its meaning, as `%`.
const SEGMENT: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'/')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'[')
    .add(b']')
    .add(b'\\')
    .add(b'^')
    .add(b'|');

/// What a name or a value of the query encodes: all but letters, digits and `-._~`, so a
/// mail client never changes the URL.
const QUERY: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// The protocol and the host of the URLs: the ones of the request that runs now, or
/// `APP_URL` outside a request, as in a command.
fn origin() -> String {
    crate::request::Scope::origin()
        .unwrap_or_else(|| Config::get::<App>().url.trim_end_matches('/').to_string())
}

/// The URL of the route with the name, as `https://example.com/users/7?tab=posts`.
pub(crate) fn route(name: &str, params: impl Serialize) -> Result<String> {
    Ok(format!("{}{}", origin(), build(name, object(params)?)?))
}

/// A URL of the route with the name that nobody may change, and that may expire.
pub(crate) fn signed(
    name: &str,
    params: impl Serialize,
    expires_in: Option<Duration>,
) -> Result<String> {
    sign(name, object(params)?, expires_in, false)
}

/// A URL of [`signed()`] that the middleware `signed_url` accepts only once.
#[cfg(feature = "cache")]
pub(crate) fn single_use(
    name: &str,
    params: impl Serialize,
    expires_in: Duration,
) -> Result<String> {
    sign(name, object(params)?, Some(expires_in), true)
}

fn sign(
    name: &str,
    mut params: Map<String, Value>,
    expires_in: Option<Duration>,
    once: bool,
) -> Result<String> {
    if let Some(reserved) = ["signature", "expires", ONCE]
        .into_iter()
        .find(|name| params.contains_key(*name))
    {
        return Err(Exception::new(format!(
            "A signed URL keeps the name `{reserved}` of the query for itself: give the \
             parameter another name."
        ))
        .code("E_RESERVED_PARAMETER"));
    }

    // Without it, two URLs of the same second would be the same one.
    if once {
        params.insert(ONCE.to_string(), crate::session::random_text()?.into());
    }

    let expires_at = match expires_in {
        Some(expires_in) => Some(
            SystemTime::now()
                .checked_add(expires_in)
                .ok_or_else(|| {
                    Exception::new("The time of the signed URL is too long.")
                        .code("E_INVALID_PARAMETERS")
                })?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        ),
        None => None,
    };
    // The path and the query, not the host, so a proxy with `https` does not break it.
    let url = athenna_crypt::framework::sign_url(INFO, &build(name, params)?, expires_at)
        .map_err(|error| Exception::new(format!("The URL could not be signed: {error}")))?;

    Ok(format!("{}{url}", origin()))
}

/// The parameters as a JSON object: `()` is none.
fn object(params: impl Serialize) -> Result<Map<String, Value>> {
    match serde_json::to_value(params) {
        Ok(Value::Object(params)) => Ok(params),
        Ok(Value::Null) => Ok(Map::new()),
        _ => Err(Exception::new(
            "The parameters of a URL are a JSON object, as `json!({ \"id\": 7 })`.",
        )
        .code("E_INVALID_PARAMETERS")),
    }
}

/// The path and the query of a route: the parameters with the names of the path fill it,
/// and the others go to the query.
fn build(name: &str, mut params: Map<String, Value>) -> Result<String> {
    let table = crate::router::table()?;
    let Some(url) = table.named(name).map(|route| route.url.clone()) else {
        return Err(Exception::new(format!(
            "No route is named `{name}`: give one the name with `.name(\"{name}\")`."
        ))
        .code("E_ROUTE_NOT_FOUND"));
    };
    let mut path = String::new();

    for segment in url.split('/').skip(1) {
        if segment == "*" {
            // `*` takes the rest of the path, as `docs/intro.md`.
            if let Some(rest) = params.shift_remove("*").filter(|rest| !rest.is_null()) {
                let rest = text(name, "*", &rest)?;

                for part in rest.split('/') {
                    path.push('/');
                    path.extend(utf8_percent_encode(part, SEGMENT));
                }
            }

            continue;
        }

        path.push('/');

        match segment.strip_prefix(':') {
            Some(param) => {
                let value = params
                    .shift_remove(param)
                    .filter(|value| !value.is_null())
                    .ok_or_else(|| {
                        Exception::new(format!(
                            "The route `{name}` needs the parameter `{param}` for its path {url}."
                        ))
                        .code("E_MISSING_PARAMETER")
                    })?;

                path.extend(utf8_percent_encode(&text(name, param, &value)?, SEGMENT));
            }
            None => path.push_str(segment),
        }
    }

    if path.is_empty() {
        path.push('/');
    }

    let mut pairs = Vec::new();

    for (key, value) in &params {
        pairs_of(
            &utf8_percent_encode(key, QUERY).to_string(),
            value,
            &mut pairs,
        );
    }

    let mut url = path;

    if !pairs.is_empty() {
        url.push('?');
        url.push_str(&pairs.join("&"));
    }

    Ok(url)
}

/// The text of a parameter of a path, which is a text, a number or a boolean.
fn text(name: &str, param: &str, value: &Value) -> Result<String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        Value::Number(_) | Value::Bool(_) => Ok(value.to_string()),
        _ => Err(Exception::new(format!(
            "The parameter `{param}` of the route `{name}` is a text, a number or a boolean."
        ))
        .code("E_INVALID_PARAMETERS")),
    }
}

/// The pairs of the query of a value, with brackets for lists and objects, as
/// `tags[]=a&tags[]=b` and `filter[status]=paid`, encoded.
fn pairs_of(key: &str, value: &Value, pairs: &mut Vec<String>) {
    match value {
        Value::Null => {}
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                // An index keeps the fields of each object together.
                let inner = match item {
                    Value::Array(_) | Value::Object(_) => format!("{key}%5B{index}%5D"),
                    _ => format!("{key}%5B%5D"),
                };

                pairs_of(&inner, item, pairs);
            }
        }
        Value::Object(fields) => {
            for (field, item) in fields {
                let field = utf8_percent_encode(field, QUERY);

                pairs_of(&format!("{key}%5B{field}%5D"), item, pairs);
            }
        }
        Value::String(text) => pairs.push(format!("{key}={}", utf8_percent_encode(text, QUERY))),
        other => pairs.push(format!("{key}={other}")),
    }
}

/// The error of a URL that [`check_url`](athenna_crypt::framework::check_url) refused.
pub(crate) fn refused(error: SignedUrlError) -> Exception {
    match error {
        SignedUrlError::Key(error) => Exception::new(format!(
            "The signature of the URL could not be checked: {error}"
        )),
        SignedUrlError::Incorrect => {
            ForbiddenException::new("The signature of the URL is not valid.")
                .code("E_INVALID_SIGNATURE")
        }
        SignedUrlError::Expired => {
            ForbiddenException::new("The URL expired.").code("E_EXPIRED_SIGNATURE")
        }
    }
}

/// Check a signed URL as it came, without the names to ignore and the ones of
/// `http.signed_urls.ignore`, with the key of a use, and give the pairs of its query that
/// the signature covers.
pub(crate) fn check_raw(
    info: &str,
    path: &str,
    query: Option<&str>,
    ignore: &[String],
) -> Result<Vec<(String, String)>, SignedUrlError> {
    let config = Config::get::<HttpConfig>();
    let ignore: Vec<&str> = ignore
        .iter()
        .chain(&config.signed_urls.ignore)
        .map(String::as_str)
        .collect();

    athenna_crypt::framework::check_url(info, path, query, &ignore)
}

/// Check the signature of the URL of a request.
fn check<S: crate::schema::RouteSchema>(
    request: &Request<S>,
    ignore: &[String],
) -> Result<Option<String>, SignedUrlError> {
    let uri = &request.parts.uri;
    let pairs = check_raw(INFO, uri.path(), uri.query(), ignore)?;

    Ok(pairs
        .into_iter()
        .find(|(name, _)| name == ONCE)
        .map(|(_, text)| text))
}

/// Mark a URL that works once as used, or refuse it when it already was.
#[cfg(feature = "cache")]
async fn spend(query: Option<&str>, once: &str) -> Result<()> {
    let store = athenna_cache::Cache::store("default")?;

    // Without the cache, every use would look like the first one.
    if store.config().enabled == Some(false) {
        return Err(
            Exception::new("A URL that works once needs the cache, which is turned off.")
                .code("E_SIGNATURE_CACHE"),
        );
    }

    let expires = url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
        .find(|(name, _)| name == "expires")
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(u64::MAX);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // The clock of another server may be a little behind this one.
    let ttl = Duration::from_secs(expires.saturating_sub(now)) + CLOCKS;
    let is_first = store
        .add(&format!("athenna:signed-url:{once}"), true)
        .ttl(ttl)
        .await?;

    if is_first {
        return Ok(());
    }

    Err(ForbiddenException::new("This URL was already used.").code("E_USED_SIGNATURE"))
}

#[cfg(not(feature = "cache"))]
#[allow(
    clippy::unused_async,
    reason = "the same function of the feature `cache`"
)]
async fn spend(_: Option<&str>, _: &str) -> Result<()> {
    Err(
        Exception::new("A URL that works once needs the feature `cache` of athenna-http.")
            .code("E_SIGNATURE_CACHE"),
    )
}

/// Tell if the URL of the request has a valid signature, out of the names of
/// `http.signed_urls.ignore`. Never for one that works once, as this does not ask the cache.
pub(crate) fn is_signed<S: crate::schema::RouteSchema>(request: &Request<S>) -> bool {
    check(request, &[]).is_ok_and(|once| once.is_none())
}

/// Refuses a request whose URL is not one of [`Route::signed_url()`] or
/// [`Route::temporary_signed_url()`], or was changed, or expired, with a 403. It is the
/// middleware `signed_url`.
///
/// [`Route::signed_url()`]: crate::Route::signed_url
/// [`Route::temporary_signed_url()`]: crate::Route::temporary_signed_url
///
/// The code of the error tells why: `E_INVALID_SIGNATURE` for a URL without the signature
/// or changed, `E_EXPIRED_SIGNATURE` for one that expired, as to offer a new link, and
/// `E_USED_SIGNATURE` for a second use of one that works once.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// Route::get("/unsubscribe/:user", async |ctx: Context| ctx.response.send(()))
///     .name("unsubscribe")
///     .middleware("signed_url");
///
/// // The tracking of the mail clients may be added to the links.
/// Route::get("/invoices/:id", async |ctx: Context| ctx.response.send(()))
///     .name("invoices.download")
///     .middleware(ValidateSignature::ignore(["utm_source", "utm_campaign"]));
/// ```
#[derive(Debug, Clone, Default)]
pub struct ValidateSignature {
    ignore: Vec<String>,
}

impl ValidateSignature {
    /// The check of every name of the query, as the middleware `signed_url`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let signed = ValidateSignature::new();
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// The check without some names of the query, as the ones that mail clients add.
    /// Anybody may change them, so never trust their values. `APP_SIGNED_URL_IGNORE`
    /// leaves names out of every check.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let signed = ValidateSignature::ignore(["utm_source", "utm_campaign", "fbclid"]);
    /// ```
    pub fn ignore<N: Into<String>>(names: impl IntoIterator<Item = N>) -> Self {
        Self {
            ignore: names.into_iter().map(Into::into).collect(),
        }
    }
}

impl Middleware for ValidateSignature {
    async fn handle(&self, ctx: Context) -> Result<()> {
        match check(&ctx.request, &self.ignore).map_err(refused)? {
            Some(once) => spend(ctx.request.parts.uri.query(), &once).await,
            None => Ok(()),
        }
    }
}
