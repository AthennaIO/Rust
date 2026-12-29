//! Environment variables and typed configuration.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io).
//!
//! A section of the configuration is a struct, read from the environment. Code reads its
//! fields, so a wrong name does not compile:
//!
//! ```
//! use athenna_config::prelude::*;
//!
//! #[section("docs_lib.billing")]
//! pub struct Billing {
//!     #[env("DOCS_LIB_BILLING_URL", default = "http://localhost:3300")]
//!     pub url: String,
//!
//!     #[env("DOCS_LIB_BILLING_API_KEY")]
//!     pub api_key: Option<Secret<String>>,
//! }
//!
//! # fn main() -> Result<(), ConfigError> {
//! let billing = Config::get::<Billing>();
//!
//! assert_eq!(billing.url, "http://localhost:3300");
//!
//! // In a test, a value changes by its key. The name and the type are checked.
//! Config::set("docs_lib.billing.url", "http://localhost:4000")?;
//!
//! assert_eq!(Config::get::<Billing>().url, "http://localhost:4000");
//! # Ok(())
//! # }
//! ```
//!
//! | Item | What it does |
//! | --- | --- |
//! | [`#[section]`](section) | Turns a struct into a section, with `#[env]` in its fields |
//! | [`#[config]`](config) | Builds a section with code, as a map of disks |
//! | [`Config`] | Reads the sections, checks them at the boot and changes them in tests |
//! | [`env()`] | Reads one variable, with the type of the default value |
//! | [`Env`] | Reads the `.env` file |
//! | [`App`] and [`Rc`] | The sections that every application has |

// The macros write `::athenna_config`, which also has to work inside this crate.
extern crate self as athenna_config;

mod app;
mod dotenv;
mod env;
mod error;
mod store;
mod text;

pub use app::{App, Environment, Rc};
pub use athenna_config_macros::{config, section};
pub use env::{DefaultFor, Env, env};
pub use error::{ConfigError, Problem, Problems};
pub use store::{Config, ConfigSection, FromEnv, Section};

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{
        App, Config, ConfigError, ConfigSection, DefaultFor, Env, Environment, FromEnv, Section,
        config, env, section,
    };
    pub use athenna_common::Secret;
}

/// Used by the code that the macros write. Do not use it: it changes without notice.
#[doc(hidden)]
pub mod __private {
    pub use crate::env::Fallback;
    pub use crate::env::field::{fallback, or_fallback, required, with_default};
    pub use crate::store::{Built, Registration, SECTIONS, version};
    pub use crate::text::{Options, Unit};
    pub use linkme;
    pub use serde;

    /// `#[value("key")]` of a service: the value, or the default when it cannot be read.
    #[doc(hidden)]
    pub fn value_or<T: serde::de::DeserializeOwned>(key: &str, default: impl FnOnce() -> T) -> T {
        crate::store::read_value(key).unwrap_or_else(|_| default())
    }

    /// What is wrong with `#[value("key")]`, for the check at the boot. A missing key is
    /// fine when the field has a default.
    #[doc(hidden)]
    pub fn value_problem<T: serde::de::DeserializeOwned>(
        key: &str,
        has_default: bool,
    ) -> Option<String> {
        match crate::store::read_value::<T>(key) {
            Ok(_) => None,
            Err(crate::ConfigError::UnknownKey { .. }) if has_default => None,
            Err(error) => Some(error.to_string()),
        }
    }

    /// Read the variables of a `.env` text. Only for the tests.
    #[doc(hidden)]
    pub fn parse_dotenv(text: &str) -> Vec<(String, String)> {
        crate::dotenv::parse(text).into_iter().collect()
    }
}
