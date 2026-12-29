//! The macros of [athenna-ioc](https://crates.io/crates/athenna-ioc).
//!
//! Do not install this crate alone: `athenna-ioc` brings it.

mod krate;
mod mock;
mod provider;
mod service;

use proc_macro::TokenStream;

/// Make a struct a service, which other services receive with `Inject<T>`.
///
/// Each field is filled when the service is created:
///
/// | Field | Receives |
/// | --- | --- |
/// | `Inject<T>` | The service `T`, created the first time it is used |
/// | `Section<T>` | A section of the configuration |
/// | `#[value("key")]` | One value of the configuration |
/// | Anything else | Its `Default` |
///
/// There is one value of the service for the whole application. Use
/// `#[service(transient)]` when each use needs a new one.
///
/// On a function, it creates a service with code. On an `impl`, it lets the tests replace
/// its methods, with `Type::mock()`.
///
/// # Examples
///
/// ```
/// use athenna_ioc::prelude::*;
///
/// #[service]
/// struct Users;
///
/// impl Users {
///     fn name(&self, id: u32) -> String {
///         format!("user {id}")
///     }
/// }
///
/// #[service]
/// struct Greeter {
///     users: Inject<Users>,
/// }
///
/// let greeter = Ioc::get::<Greeter>();
///
/// assert_eq!(greeter.users.name(1), "user 1");
/// ```
///
/// A value of the configuration, with a default when the key does not exist:
///
/// ```
/// use athenna_ioc::prelude::*;
///
/// #[service]
/// struct Mailer {
///     #[value("app.name")]
///     from: String,
///
///     #[value("app.mailer.retries", default = 3)]
///     retries: u32,
/// }
///
/// let mailer = Ioc::get::<Mailer>();
///
/// assert_eq!(mailer.from, "Athenna");
/// assert_eq!(mailer.retries, 3);
/// ```
///
/// On the `impl`, so a test can replace a method. Only one `impl` of a type can have it:
///
/// ```
/// use athenna_ioc::prelude::*;
///
/// #[service]
/// struct Clock;
///
/// #[service]
/// impl Clock {
///     fn hour(&self) -> u8 {
///         12
///     }
/// }
///
/// assert_eq!(Ioc::get::<Clock>().hour(), 12);
/// ```
///
/// ```compile_fail,E0592
/// use athenna_ioc::prelude::*;
///
/// #[service]
/// struct Clock;
///
/// #[service]
/// impl Clock {
///     fn hour(&self) -> u8 {
///         12
///     }
/// }
///
/// #[service]
/// impl Clock {
///     fn minute(&self) -> u8 {
///         30
///     }
/// }
/// ```
#[proc_macro_attribute]
pub fn service(attribute: TokenStream, item: TokenStream) -> TokenStream {
    service::expand(attribute.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Make a struct a service provider: it runs when the application starts and stops.
///
/// The boot finds every provider by itself. Implement `Provider` to choose what it does.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_ioc::prelude::*;
///
/// #[provider]
/// struct AppProvider;
///
/// impl Provider for AppProvider {
///     async fn boot(&self) -> Result<()> {
///         Ok(())
///     }
///
///     fn applications(&self) -> Vec<Application> {
///         vec![Application::Http]
///     }
/// }
/// ```
#[proc_macro_attribute]
pub fn provider(attribute: TokenStream, item: TokenStream) -> TokenStream {
    provider::expand(attribute.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
