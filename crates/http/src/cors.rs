//! Cross-origin requests: who may call the application from the JavaScript of another
//! site, in `http.cors`.

use std::sync::{Arc, Mutex, PoisonError};

use athenna_config::Config;
use http::header::{
    ACCESS_CONTROL_ALLOW_CREDENTIALS, ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS,
    ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_EXPOSE_HEADERS, ACCESS_CONTROL_MAX_AGE,
    ACCESS_CONTROL_REQUEST_HEADERS, ACCESS_CONTROL_REQUEST_METHOD, ORIGIN, VARY,
};
use http::{HeaderMap, HeaderName, HeaderValue, Method, Uri};
use regex::Regex;

use crate::config::{HttpConfig, HttpCors};
use crate::dispatch::matches_pattern;

/// What a request asks of CORS.
pub(crate) struct CorsRequest {
    /// The rules, when they cover the path of the request.
    rules: Option<Arc<Rules>>,
    origin: Option<String>,
    /// The method and the headers that a preflight asks for.
    preflight: Option<(String, Option<String>)>,
}

impl CorsRequest {
    /// Read the `Origin` of a request, and whether it is a preflight.
    pub(crate) fn read(method: &Method, uri: &Uri, headers: &HeaderMap) -> Self {
        let Some(rules) = rules().filter(|rules| rules.covers(uri.path())) else {
            return Self {
                rules: None,
                origin: None,
                preflight: None,
            };
        };
        let text = |name: HeaderName| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(ToString::to_string)
        };
        let origin = text(ORIGIN);
        let preflight = (*method == Method::OPTIONS && origin.is_some())
            .then(|| text(ACCESS_CONTROL_REQUEST_METHOD))
            .flatten()
            .map(|asked| (asked, text(ACCESS_CONTROL_REQUEST_HEADERS)));

        Self {
            rules: Some(rules),
            origin,
            preflight,
        }
    }

    /// Tell if the request is a preflight that CORS answers by itself, before the routes.
    pub(crate) fn is_preflight(&self) -> bool {
        self.preflight.is_some()
    }

    /// Write the headers of CORS on an answer. A header that the answer already has stays.
    pub(crate) fn write(&self, headers: &mut HeaderMap) {
        let Some(rules) = &self.rules else {
            return;
        };

        if !rules.any_origin() || rules.config.credentials {
            vary(headers, "Origin");
        }

        let Some(origin) = &self.origin else {
            return;
        };

        if !rules.allows(origin) {
            return;
        }

        let allowed = if rules.any_origin() && !rules.config.credentials {
            "*"
        } else {
            origin.as_str()
        };

        insert(headers, ACCESS_CONTROL_ALLOW_ORIGIN, allowed);

        if rules.config.credentials {
            insert(headers, ACCESS_CONTROL_ALLOW_CREDENTIALS, "true");
        }

        match &self.preflight {
            Some((method, asked)) => {
                let methods = if rules.config.methods.iter().any(|each| each == "*") {
                    method.clone()
                } else {
                    rules.config.methods.join(", ")
                };

                insert(headers, ACCESS_CONTROL_ALLOW_METHODS, &methods);

                let allowed = if rules.config.allowed_headers.iter().any(|each| each == "*") {
                    asked.clone().unwrap_or_default()
                } else {
                    rules.config.allowed_headers.join(", ")
                };

                if !allowed.is_empty() {
                    insert(headers, ACCESS_CONTROL_ALLOW_HEADERS, &allowed);
                }

                vary(headers, "Access-Control-Request-Headers");

                if let Some(max_age) = rules.config.max_age {
                    insert(
                        headers,
                        ACCESS_CONTROL_MAX_AGE,
                        &max_age.as_secs().to_string(),
                    );
                }
            }
            None => {
                if !rules.config.exposed_headers.is_empty() {
                    insert(
                        headers,
                        ACCESS_CONTROL_EXPOSE_HEADERS,
                        &rules.config.exposed_headers.join(", "),
                    );
                }
            }
        }
    }
}

/// `http.cors`, with its patterns of origins read once for each value.
struct Rules {
    config: HttpCors,
    patterns: Vec<Regex>,
}

static RULES: Mutex<Option<Arc<Rules>>> = Mutex::new(None);

/// The rules of `http.cors`, or `None` when it is off or allows no origin.
fn rules() -> Option<Arc<Rules>> {
    let config = Config::get::<HttpConfig>();
    let config = &config.cors;

    if !config.enabled || (config.origins.is_empty() && config.origin_patterns.is_empty()) {
        return None;
    }

    let mut cached = RULES.lock().unwrap_or_else(PoisonError::into_inner);

    if let Some(rules) = &*cached
        && same(&rules.config, config)
    {
        return Some(Arc::clone(rules));
    }

    let patterns = config
        .origin_patterns
        .iter()
        .filter_map(|pattern| Regex::new(&format!("^(?:{pattern})$")).ok())
        .collect();
    let rules = Arc::new(Rules {
        config: config.clone(),
        patterns,
    });

    *cached = Some(Arc::clone(&rules));

    Some(rules)
}

/// Two configurations with the same patterns of origins, so the regular expressions are
/// not compiled again.
fn same(one: &HttpCors, other: &HttpCors) -> bool {
    one.origin_patterns == other.origin_patterns
        && one.origins == other.origins
        && one.paths == other.paths
        && one.methods == other.methods
        && one.allowed_headers == other.allowed_headers
        && one.exposed_headers == other.exposed_headers
        && one.max_age == other.max_age
        && one.credentials == other.credentials
}

impl Rules {
    /// Tell if the path answers CORS: any path without `paths`.
    fn covers(&self, path: &str) -> bool {
        self.config.paths.is_empty()
            || self.config.paths.iter().any(|pattern| {
                let pattern = if pattern.starts_with('/') || pattern == "*" {
                    pattern.clone()
                } else {
                    format!("/{pattern}")
                };

                matches_pattern(&pattern, path)
            })
    }

    fn any_origin(&self) -> bool {
        self.config.origins.iter().any(|origin| origin == "*")
    }

    /// Tell if an origin may call the application: `*`, the origin itself, a pattern of
    /// `origins` with `*`, as `https://*.example.com`, or one of `origin_patterns`.
    fn allows(&self, origin: &str) -> bool {
        let origin = origin.to_ascii_lowercase();

        self.config.origins.iter().any(|allowed| {
            let allowed = allowed.to_ascii_lowercase();

            allowed == "*"
                || allowed == origin
                || (allowed.contains('*') && matches_pattern(&allowed, &origin))
        }) || self
            .patterns
            .iter()
            .any(|pattern| pattern.is_match(&origin))
    }
}

fn insert(headers: &mut HeaderMap, name: HeaderName, value: &str) {
    if headers.contains_key(&name) {
        return;
    }

    if let Ok(value) = HeaderValue::from_str(value) {
        headers.insert(name, value);
    }
}

/// Add a name to `Vary`, once.
fn vary(headers: &mut HeaderMap, name: &str) {
    let current = headers
        .get(VARY)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();

    if current
        .split(',')
        .any(|each| each.trim().eq_ignore_ascii_case(name) || each.trim() == "*")
    {
        return;
    }

    let value = if current.is_empty() {
        name.to_string()
    } else {
        format!("{current}, {name}")
    };

    if let Ok(value) = HeaderValue::from_str(&value) {
        headers.insert(VARY, value);
    }
}
