//! Macros of `athenna-config`.
//!
//! Do not install this crate: `athenna-config` already brings these macros. They
//! live here only because Rust requires macros to be in a crate of their own.

mod krate;
mod section;

use proc_macro::TokenStream;

/// Turn a struct into a section of the configuration, read from the environment.
///
/// Each field says where its value comes from:
///
/// - `#[env("NAME")]` reads a variable. The options are `default = ...`, `required`,
///   `separator = ","` for a list, and `seconds`, `minutes` or `millis` for a
///   `Duration` written as a number.
/// - `#[default(value)]` is a fixed value, and `#[default]` is the default of the type.
/// - A field without an attribute is another struct with `#[section(nested)]`.
///
/// The key, used by [`Config::set`](../athenna_config/struct.Config.html#method.set)
/// and in the messages, is the one in `#[section("key")]`. Without it, the name of the
/// struct in `snake_case` is used. The macro adds `Serialize` and `Deserialize`, and
/// registers the section, so `Config::load()` checks it when the application starts.
///
/// A field without `default` takes the default of its type when the variable is
/// missing, so its type needs `Default`. With `required`, a missing variable stops the
/// boot.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use std::time::Duration;
///
/// #[section("docs.billing")]
/// pub struct Billing {
///     #[env("DOCS_BILLING_URL", default = "http://localhost:3300")]
///     pub url: String,
///
///     #[env("DOCS_BILLING_API_KEY")]
///     pub api_key: Option<Secret<String>>,
///
///     #[env("DOCS_BILLING_TIMEOUT", seconds, default = 10)]
///     pub timeout: Duration,
///
///     #[default(3)]
///     pub retries: u32,
///
///     pub limits: Limits,
/// }
///
/// #[section(nested)]
/// pub struct Limits {
///     #[env("DOCS_BILLING_PER_MINUTE", default = 60)]
///     pub per_minute: u32,
/// }
///
/// let billing = Config::get::<Billing>();
///
/// assert_eq!(billing.url, "http://localhost:3300");
/// assert_eq!(billing.timeout, Duration::from_secs(10));
/// assert_eq!(billing.limits.per_minute, 60);
/// ```
#[proc_macro_attribute]
pub fn section(arguments: TokenStream, item: TokenStream) -> TokenStream {
    section::expand(arguments.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Build a section with code, when the environment is not enough, as a map of disks.
///
/// The function returns a struct with `#[section]`, and takes its place: the key is the
/// one of that struct. Inside it, [`env()`](../athenna_config/fn.env.html) reads a
/// variable.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use std::collections::BTreeMap;
///
/// #[section("docs.storage")]
/// pub struct Storage {
///     #[env("DOCS_STORAGE_DISK", default = "local")]
///     pub default: String,
///
///     #[default]
///     pub disks: BTreeMap<String, String>,
/// }
///
/// #[config]
/// fn storage() -> Storage {
///     Storage {
///         default: env("DOCS_STORAGE_DISK", "local"),
///         disks: BTreeMap::from([
///             ("local".to_string(), env("DOCS_STORAGE_ROOT", "storage")),
///         ]),
///     }
/// }
///
/// assert_eq!(Config::get::<Storage>().disks["local"], "storage");
/// ```
#[proc_macro_attribute]
pub fn config(arguments: TokenStream, item: TokenStream) -> TokenStream {
    section::expand_function(arguments.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
