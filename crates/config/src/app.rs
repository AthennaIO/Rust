use std::collections::BTreeMap;
use std::convert::Infallible;
use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

use athenna_common::Secret;
use serde::{Deserialize, Serialize};

use crate::section;

/// The section `app`, with what every application has.
///
/// # Examples
///
/// ```
/// # use athenna_config::prelude::*;
/// let app = Config::get::<App>();
///
/// assert_eq!(app.locale, "en");
/// ```
#[section("app")]
#[derive(Debug, Clone)]
pub struct App {
    /// The name of the application, from `APP_NAME`.
    #[env("APP_NAME", default = "Athenna")]
    pub name: String,

    /// The environment, from `APP_ENV`. Without it, `production`.
    #[env("APP_ENV", default = "production")]
    pub environment: Environment,

    /// Show the details of errors, from `APP_DEBUG`. It is `false` without it, so a
    /// server that forgot the variable does not show them.
    #[env("APP_DEBUG", default = false)]
    pub debug: bool,

    /// Where the application is, from `APP_URL`.
    #[env("APP_URL", default = "http://localhost:3000")]
    pub url: String,

    /// The language, from `APP_LOCALE`.
    #[env("APP_LOCALE", default = "en")]
    pub locale: String,

    /// The key that signs and encrypts, from `APP_KEY`.
    #[env("APP_KEY")]
    pub key: Option<Secret<String>>,

    /// The keys used before `APP_KEY`, from `APP_PREVIOUS_KEYS`, separated by commas. They
    /// still decrypt what they encrypted, and never encrypt again.
    #[env("APP_PREVIOUS_KEYS", default = [])]
    pub previous_keys: Vec<Secret<String>>,

    /// The version, from `APP_VERSION`.
    #[env("APP_VERSION", default = "1.0.0")]
    pub version: String,

    /// What the application does, from `APP_DESCRIPTION`.
    #[env("APP_DESCRIPTION", default = "")]
    pub description: String,

    /// Where the code is, from `APP_SOURCE`.
    #[env("APP_SOURCE", default = "")]
    pub source: String,

    /// Where the documentation is, from `APP_DOCUMENTATION`.
    #[env("APP_DOCUMENTATION", default = "")]
    pub documentation: String,

    /// Show errors with `Exception::prettify()` in the terminal, from `LOG_PRETTY`.
    #[env("LOG_PRETTY", default = true)]
    pub prettify_exception: bool,
}

/// The environment of the application, as `local`, `test` or `production`.
///
/// Any name is accepted, so a project may have its own, as `staging`.
///
/// # Examples
///
/// ```
/// # use athenna_config::prelude::*;
/// let environment = Environment::from("local");
///
/// assert!(environment.is_local());
/// assert_eq!(environment, "local");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Environment(String);

impl Environment {
    /// The name of the environment.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// assert_eq!(Environment::from("staging").as_str(), "staging");
    /// ```
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Check if it is `local`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// assert!(Environment::from("local").is_local());
    /// ```
    pub fn is_local(&self) -> bool {
        self.0 == "local"
    }

    /// Check if it is `development`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// assert!(Environment::from("development").is_development());
    /// ```
    pub fn is_development(&self) -> bool {
        self.0 == "development"
    }

    /// Check if it is `test`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// assert!(Environment::from("test").is_test());
    /// ```
    pub fn is_test(&self) -> bool {
        self.0 == "test"
    }

    /// Check if it is `production`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// assert!(Environment::from("production").is_production());
    /// ```
    pub fn is_production(&self) -> bool {
        self.0 == "production"
    }
}

impl From<&str> for Environment {
    fn from(name: &str) -> Self {
        Self(name.to_string())
    }
}

impl From<String> for Environment {
    fn from(name: String) -> Self {
        Self(name)
    }
}

impl FromStr for Environment {
    type Err = Infallible;

    fn from_str(name: &str) -> Result<Self, Infallible> {
        Ok(Self::from(name))
    }
}

impl Display for Environment {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl PartialEq<str> for Environment {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for Environment {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

/// The section `rc`, with what was in `.athennarc.json` and is not a registration.
///
/// The boot of the application fills it: `directories` goes to `Path`, and
/// `environments` has the environments it runs in, such as `http` or `worker`.
///
/// # Examples
///
/// ```
/// # use athenna_config::prelude::*;
/// # use athenna_config::Rc;
/// # fn main() -> Result<(), ConfigError> {
/// Config::set("rc.environments", ["http"])?;
///
/// assert_eq!(Config::get::<Rc>().environments, ["http"]);
/// # Ok(())
/// # }
/// ```
#[section("rc")]
#[derive(Debug, Clone)]
pub struct Rc {
    /// Folders that are not in the usual place, as `views` in `resources/templates`.
    #[default]
    pub directories: BTreeMap<String, String>,

    /// Templates of `make:*` commands that the project replaced.
    #[default]
    pub templates: BTreeMap<String, String>,

    /// The environments the application runs in, such as `http`, `console` or `worker`.
    #[default]
    pub environments: Vec<String>,
}
