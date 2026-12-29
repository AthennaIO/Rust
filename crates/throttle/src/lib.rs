//! Respect the rate limits of the APIs you consume.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). A [`Throttle`]
//! runs the calls to an API in the order they arrive, and waits when one of its rules has
//! no room left, up to a timeout. It may rotate among many [`Target`]s, as API keys, retry the calls that
//! fail and copy the counters that the API sends in its headers.
//!
//! The counters live in a store of `athenna-cache`. Each change takes a lock of the store,
//! so the servers that share a Redis never pass a rule together.
//!
//! ```
//! use athenna_common::prelude::*;
//! use athenna_throttle::prelude::*;
//!
//! # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
//! let name = Throttle::build("docs:lib")
//!     .add_rule(Rule::per_minute(600))
//!     .add_rule(Rule::per_month(200_000))
//!     .schedule(async |_| Ok("Ana"))
//!     .await?;
//! # Ok::<(), Exception>(())
//! # })?;
//! # Ok::<(), Exception>(())
//! ```

mod config;
mod context;
mod counter;
mod error;
mod rule;
mod state;
mod target;
mod throttle;

pub use config::ThrottleConfig;
pub use context::{Decision, PendingContext, Reason, RetryContext, Selection};
pub use error::ThrottleError;
pub use rule::{Rule, Window};
pub use target::{SyncState, Target};
pub use throttle::Throttle;

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{
        Decision, Reason, Rule, Selection, Target, Throttle, ThrottleConfig, ThrottleError, Window,
    };
}
