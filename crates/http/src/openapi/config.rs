//! What the OpenAPI document says of the whole API: the section `openapi`.

use std::collections::BTreeMap;

use athenna_common::{Value, json};
use athenna_config::prelude::*;
use serde::{Deserialize, Serialize};

/// What the OpenAPI document says of the whole API, the section `openapi`. Each route
/// adds its own part, from its [`RouteSchema`](crate::RouteSchema) and its `///`.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// #[config]
/// fn openapi() -> OpenApiConfig {
///     OpenApiConfig {
///         description: Some("The orders of the shop.".to_string()),
///         tags: vec![OpenApiTag::new("orders").description("Create and follow orders.")],
///         security_schemes: OpenApiConfig::security_schemes([
///             ("bearer", SecurityScheme::bearer().bearer_format("JWT")),
///             ("apiKey", SecurityScheme::api_key("x-api-key")),
///         ]),
///         ..OpenApiConfig::default()
///     }
/// }
///
/// assert_eq!(Config::get::<OpenApiConfig>().tags[0].name, "orders");
/// ```
#[section("openapi")]
#[derive(Debug, Clone)]
pub struct OpenApiConfig {
    /// The title of the API. Without it, `app.name`.
    #[default]
    pub title: Option<String>,

    /// The version of the API. Without it, `app.version`.
    #[default]
    pub version: Option<String>,

    /// What the API does, in Markdown. Without it, `app.description`.
    #[default]
    pub description: Option<String>,

    /// The URLs where the API answers, as `https://api.example.com`.
    #[default]
    pub servers: Vec<String>,

    /// The tags of the routes, with what each one means, in the order Swagger UI shows
    /// them.
    #[default]
    pub tags: Vec<OpenApiTag>,

    /// The ways to authenticate, by name, that `.security(name)` of a route uses.
    #[default]
    pub security_schemes: BTreeMap<String, SecurityScheme>,

    /// The security schemes that every route needs, by name.
    #[default]
    pub security: Vec<String>,

    /// A page with more about the API.
    #[default]
    pub external_docs: Option<ExternalDocs>,
}

impl Default for OpenApiConfig {
    /// The configuration of the environment, as when there is no `#[config]` function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert!(OpenApiConfig::default().tags.is_empty());
    /// ```
    fn default() -> Self {
        Self::from_env()
    }
}

impl OpenApiConfig {
    /// The security schemes, by name, for `security_schemes`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let schemes = OpenApiConfig::security_schemes([("bearer", SecurityScheme::bearer())]);
    ///
    /// assert!(schemes.contains_key("bearer"));
    /// ```
    pub fn security_schemes<N: Into<String>>(
        schemes: impl IntoIterator<Item = (N, SecurityScheme)>,
    ) -> BTreeMap<String, SecurityScheme> {
        schemes
            .into_iter()
            .map(|(name, scheme)| (name.into(), scheme))
            .collect()
    }
}

/// A tag of the routes in the OpenAPI document, with what it means.
///
/// # Examples
///
/// ```
/// use athenna_http::prelude::*;
///
/// let tag = OpenApiTag::new("orders").description("Create and follow orders.");
///
/// assert_eq!(tag.description.as_deref(), Some("Create and follow orders."));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenApiTag {
    /// The name that `.tags()` of a route uses.
    pub name: String,
    /// What the routes of the tag do, in Markdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl OpenApiTag {
    /// A tag with a name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(OpenApiTag::new("orders").name, "orders");
    /// ```
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: None,
        }
    }

    /// Say what the routes of the tag do.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let tag = OpenApiTag::new("orders").description("Create and follow orders.");
    /// ```
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// A page with more about the API, in the OpenAPI document.
///
/// # Examples
///
/// ```
/// use athenna_http::prelude::*;
///
/// let docs = ExternalDocs::new("https://example.com/docs").description("The guide.");
///
/// assert_eq!(docs.url, "https://example.com/docs");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalDocs {
    /// The URL of the page.
    pub url: String,
    /// What the page has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl ExternalDocs {
    /// A page at a URL.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let docs = ExternalDocs::new("https://example.com/docs");
    /// ```
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            description: None,
        }
    }

    /// Say what the page has.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let docs = ExternalDocs::new("https://example.com/docs").description("The guide.");
    /// ```
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// A way to authenticate, in the OpenAPI document: a token, a user and a password, or a
/// key. Swagger UI asks for it once and sends it with each request.
///
/// # Examples
///
/// ```
/// use athenna_common::json;
/// use athenna_http::prelude::*;
///
/// let scheme = SecurityScheme::api_key("x-api-key").description("The key of the account.");
///
/// assert_eq!(scheme.to_json()["in"], "header");
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecurityScheme(Value);

impl SecurityScheme {
    /// A token in `Authorization: Bearer <token>`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(SecurityScheme::bearer().to_json()["scheme"], "bearer");
    /// ```
    pub fn bearer() -> Self {
        Self(json!({ "type": "http", "scheme": "bearer" }))
    }

    /// A user and a password in `Authorization: Basic <base64>`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(SecurityScheme::basic().to_json()["scheme"], "basic");
    /// ```
    pub fn basic() -> Self {
        Self(json!({ "type": "http", "scheme": "basic" }))
    }

    /// A key in a header with this name. `.in_query()` and `.in_cookie()` move it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(SecurityScheme::api_key("x-api-key").to_json()["name"], "x-api-key");
    /// ```
    pub fn api_key(name: &str) -> Self {
        Self(json!({ "type": "apiKey", "in": "header", "name": name }))
    }

    /// The key goes in the query, with its name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let scheme = SecurityScheme::api_key("key").in_query();
    ///
    /// assert_eq!(scheme.to_json()["in"], "query");
    /// ```
    #[must_use]
    pub fn in_query(self) -> Self {
        self.with("in", "query")
    }

    /// The key goes in a cookie, with its name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let scheme = SecurityScheme::api_key("session").in_cookie();
    ///
    /// assert_eq!(scheme.to_json()["in"], "cookie");
    /// ```
    #[must_use]
    pub fn in_cookie(self) -> Self {
        self.with("in", "cookie")
    }

    /// The format of the token of `bearer()`, as `JWT`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let scheme = SecurityScheme::bearer().bearer_format("JWT");
    ///
    /// assert_eq!(scheme.to_json()["bearerFormat"], "JWT");
    /// ```
    #[must_use]
    pub fn bearer_format(self, format: &str) -> Self {
        self.with("bearerFormat", format)
    }

    /// What the scheme asks for, in Markdown.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let scheme = SecurityScheme::bearer().description("The token of the login.");
    /// ```
    #[must_use]
    pub fn description(self, description: &str) -> Self {
        self.with("description", description)
    }

    /// The scheme as JSON, as the OpenAPI document has it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(SecurityScheme::bearer().to_json()["type"], "http");
    /// ```
    pub fn to_json(&self) -> Value {
        self.0.clone()
    }

    /// The header that carries it, in lower case, so it is not a parameter of the routes.
    pub(crate) fn header(&self) -> Option<String> {
        match (self.0["type"].as_str(), self.0["in"].as_str()) {
            (Some("http"), _) => Some("authorization".to_string()),
            (Some("apiKey"), Some("header")) => self.0["name"].as_str().map(str::to_lowercase),
            _ => None,
        }
    }

    fn with(mut self, key: &str, value: &str) -> Self {
        if let Value::Object(fields) = &mut self.0 {
            fields.insert(key.to_string(), Value::from(value));
        }

        self
    }
}

impl From<Value> for SecurityScheme {
    /// Any other scheme of OpenAPI, as `oauth2`, written as its JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::json;
    /// use athenna_http::prelude::*;
    ///
    /// let scheme = SecurityScheme::from(json!({
    ///     "type": "openIdConnect",
    ///     "openIdConnectUrl": "https://example.com/.well-known/openid-configuration",
    /// }));
    /// ```
    fn from(value: Value) -> Self {
        Self(value)
    }
}
