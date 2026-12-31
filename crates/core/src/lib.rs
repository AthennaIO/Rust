//! Boot an application and its providers.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). `#[athenna::main]`
//! prepares the process and starts the runtime, and [`Ignite`] starts the application:
//! `.env`, the configuration, the routes of `#[routes]`, the providers, and then the console
//! or the HTTP server:
//!
//! ```no_run
//! use athenna_common::prelude::*;
//! use athenna_core::prelude::*;
//!
//! #[athenna_core::main]
//! async fn main() -> Result<()> {
//!     Ignite::new().console().await // `./app serve`, `./app route:list`
//! }
//! ```

extern crate self as athenna_core;

mod boot;
mod entry;
#[cfg(feature = "http")]
mod http;
mod ignite;
mod panic;
mod providers;
mod routes;
mod signal;
mod testing;

pub use athenna_core_macros::{main, routes};
#[cfg(feature = "http")]
pub use http::ServeCommand;
pub use ignite::{Console, Fire, Ignite};

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::Ignite;
    pub use athenna_core_macros::routes;
}

/// What the code of `#[athenna::main]`, `#[routes]` and `#[athenna::test]` uses. It is not
/// part of the API.
#[doc(hidden)]
pub mod __private {
    pub use crate::boot::Package;
    pub use crate::entry::{Outcome, main};
    pub use crate::routes::{CONSOLE_ROUTES, HTTP_ROUTES, Routes};
    pub use crate::testing::with_applications;
    pub use athenna_ioc::Application;
    pub use linkme;
}

// The packages that this one will use. Cargo already checks their order, and each line
// goes away when its package is used for real.
#[cfg(feature = "cron")]
use athenna_cron as _;
#[cfg(feature = "queue")]
use athenna_queue as _;
