//! The Athenna Framework.
//!
//! This crate has no code of its own. It gathers the Athenna packages behind one
//! dependency, and each package is a Cargo feature. Only the ones you enable are
//! compiled:
//!
//! ```toml
//! [dependencies]
//! athenna = { version = "0.1", features = ["http", "database"] }
//! ```
//!
//! Then one import brings everything the enabled packages offer:
//!
//! ```
//! #[allow(unused_imports)]
//! use athenna::prelude::*;
//! ```

#[cfg(doctest)]
mod guide;
#[cfg(doctest)]
mod skills;

#[cfg(feature = "artisan")]
#[doc(inline)]
pub use athenna_artisan as artisan;
#[cfg(feature = "cache")]
#[doc(inline)]
pub use athenna_cache as cache;
#[cfg(feature = "common")]
#[doc(inline)]
pub use athenna_common as common;
/// Streams: values that arrive one by one, with `stream::iter()`, `StreamExt` and the
/// macros `stream!` and `try_stream!`.
#[cfg(feature = "common")]
pub use athenna_common::stream;
/// Dates and times, from jiff: `Timestamp`, `ZonedDateTime`, `civil::Date` and more. Read the
/// time of now with `Clock::now()`.
#[cfg(feature = "common")]
pub use athenna_common::time;
#[cfg(feature = "config")]
#[doc(inline)]
pub use athenna_config as config;
#[cfg(feature = "core")]
#[doc(inline)]
pub use athenna_core as core;
/// The `main` of an application. See [`core`](mod@core).
#[cfg(feature = "core")]
pub use athenna_core::main;
#[cfg(feature = "cron")]
#[doc(inline)]
pub use athenna_cron as cron;
#[cfg(feature = "crypt")]
#[doc(inline)]
pub use athenna_crypt as crypt;
#[cfg(feature = "database")]
#[doc(inline)]
pub use athenna_database as database;
#[cfg(feature = "event")]
#[doc(inline)]
pub use athenna_event as event;
#[cfg(feature = "http")]
#[doc(inline)]
pub use athenna_http as http;
#[cfg(feature = "ioc")]
#[doc(inline)]
pub use athenna_ioc as ioc;
#[cfg(feature = "logger")]
#[doc(inline)]
pub use athenna_logger as logger;
#[cfg(feature = "mail")]
#[doc(inline)]
pub use athenna_mail as mail;
#[cfg(feature = "mcp")]
#[doc(inline)]
pub use athenna_mcp as mcp;
#[cfg(feature = "otel")]
#[doc(inline)]
pub use athenna_otel as otel;
#[cfg(feature = "queue")]
#[doc(inline)]
pub use athenna_queue as queue;
#[cfg(feature = "resource")]
#[doc(inline)]
pub use athenna_resource as resource;
#[cfg(feature = "sentry")]
#[doc(inline)]
pub use athenna_sentry as sentry;
#[cfg(feature = "storage")]
#[doc(inline)]
pub use athenna_storage as storage;
#[cfg(feature = "test")]
#[doc(inline)]
pub use athenna_test as test;
/// A test of an Athenna application. See [`test`](mod@test).
#[cfg(feature = "test")]
pub use athenna_test::test;
#[cfg(feature = "throttle")]
#[doc(inline)]
pub use athenna_throttle as throttle;
#[cfg(feature = "validator")]
#[doc(inline)]
pub use athenna_validator as validator;
#[cfg(feature = "view")]
#[doc(inline)]
pub use athenna_view as view;
#[cfg(feature = "vite")]
#[doc(inline)]
pub use athenna_vite as vite;
#[cfg(feature = "websocket")]
#[doc(inline)]
pub use athenna_websocket as websocket;

/// Everything a project needs from the enabled packages, in one import.
// The packages are still empty, so their preludes export nothing yet.
#[allow(unused_imports)]
pub mod prelude {
    #[cfg(feature = "artisan")]
    pub use athenna_artisan::prelude::*;
    #[cfg(feature = "cache")]
    pub use athenna_cache::prelude::*;
    #[cfg(feature = "common")]
    pub use athenna_common::prelude::*;
    #[cfg(feature = "config")]
    pub use athenna_config::prelude::*;
    #[cfg(feature = "core")]
    pub use athenna_core::prelude::*;
    #[cfg(feature = "cron")]
    pub use athenna_cron::prelude::*;
    #[cfg(feature = "crypt")]
    pub use athenna_crypt::prelude::*;
    #[cfg(feature = "database")]
    pub use athenna_database::prelude::*;
    #[cfg(feature = "event")]
    pub use athenna_event::prelude::*;
    #[cfg(feature = "http")]
    pub use athenna_http::prelude::*;
    #[cfg(feature = "ioc")]
    pub use athenna_ioc::prelude::*;
    #[cfg(feature = "logger")]
    pub use athenna_logger::prelude::*;
    #[cfg(feature = "mail")]
    pub use athenna_mail::prelude::*;
    #[cfg(feature = "mcp")]
    pub use athenna_mcp::prelude::*;
    #[cfg(feature = "otel")]
    pub use athenna_otel::prelude::*;
    #[cfg(feature = "queue")]
    pub use athenna_queue::prelude::*;
    #[cfg(feature = "resource")]
    pub use athenna_resource::prelude::*;
    #[cfg(feature = "sentry")]
    pub use athenna_sentry::prelude::*;
    #[cfg(feature = "storage")]
    pub use athenna_storage::prelude::*;
    #[cfg(feature = "test")]
    pub use athenna_test::prelude::*;
    #[cfg(feature = "throttle")]
    pub use athenna_throttle::prelude::*;
    #[cfg(feature = "validator")]
    pub use athenna_validator::prelude::*;
    #[cfg(feature = "view")]
    pub use athenna_view::prelude::*;
    #[cfg(feature = "vite")]
    pub use athenna_vite::prelude::*;
    #[cfg(feature = "websocket")]
    pub use athenna_websocket::prelude::*;
}
