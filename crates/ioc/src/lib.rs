//! Service container, dependency injection and service providers.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). A service is a
//! struct with `#[service]`. Other services receive it with [`Inject<T>`], and the
//! container creates it the first time it is used:
//!
//! ```
//! use athenna_ioc::prelude::*;
//!
//! #[service]
//! struct Users;
//!
//! impl Users {
//!     fn name(&self, id: u32) -> String {
//!         format!("user {id}")
//!     }
//! }
//!
//! #[service]
//! struct Greeter {
//!     users: Inject<Users>,
//! }
//!
//! impl Greeter {
//!     fn greet(&self, id: u32) -> String {
//!         format!("Hello, {}!", self.users.name(id))
//!     }
//! }
//!
//! assert_eq!(Ioc::get::<Greeter>().greet(1), "Hello, user 1!");
//! ```
//!
//! | To | Use |
//! | --- | --- |
//! | Write a service, singleton by default | `#[service]` |
//! | Write a service with a new value for each use | `#[service(transient)]` |
//! | Receive a service | A field `Inject<T>` |
//! | Receive a value of the configuration | A field with `#[value("app.name")]` |
//! | Get a service | [`Ioc::get()`] |
//! | Use a value as the service | [`Ioc::instance()`] |
//! | Check or list the services | [`Ioc::has()`] and [`Ioc::list()`] |
//! | Write a service provider | `#[provider]` and [`Provider`] |
//! | Replace a method | `Service::mock().method()`, in the tests, with `athenna-test` |

extern crate self as athenna_ioc;

mod container;
mod error;
mod inject;
#[cfg(feature = "testing")]
pub mod mock;
mod provider;
mod service;

pub use athenna_ioc_macros::{provider, service};
pub use container::{Ioc, Registration};
pub use error::{IocError, Problem, Problems};
pub use inject::Inject;
pub use provider::{Application, Provider};
pub use service::{Lifetime, Service};

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{Application, Inject, Ioc, IocError, Provider, Service, provider, service};
}

/// Used by the code that the macros write. Do not use it: it changes without notice.
#[doc(hidden)]
pub mod __private {
    pub use crate::container::{Found, SERVICES, ServiceEntry};
    pub use crate::error::problem;
    pub use crate::provider::{
        BoxedProvider, PROVIDERS, ProviderRegistration, RunProvider, providers,
    };
    pub use crate::service::{Injectable, Lifetime, field};
    pub use linkme;

    /// What the checks of `#[service]` on an `impl` use.
    #[cfg(feature = "testing")]
    pub mod mock {
        pub use crate::mock::{
            Borrowed, KeepClone, KeepNothing, KeepOwned, Owned, Reply, Returned, Text, ViaDebug,
            ViaNothing, id_of, intercept, output, when,
        };
    }
}

/// Writes the code of the mocks, only when the tests turned on the feature `testing`.
#[cfg(feature = "testing")]
#[doc(hidden)]
#[macro_export]
macro_rules! __hook {
    ($($code:tt)*) => {
        $($code)*
    };
}

/// Writes nothing: a normal build has no mocks.
#[cfg(not(feature = "testing"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __hook {
    ($($code:tt)*) => {};
}

/// Runs the body of a method so that the mocks keep what it returned, only when the tests
/// turned on the feature `testing`.
#[cfg(feature = "testing")]
#[doc(hidden)]
#[macro_export]
macro_rules! __body {
    (hooked: $hooked:block plain: $plain:block) => {
        $hooked
    };
}

/// Runs the body of a method as it is written: a normal build has no mocks.
#[cfg(not(feature = "testing"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __body {
    (hooked: $hooked:block plain: $plain:block) => {
        $plain
    };
}
