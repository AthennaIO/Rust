use athenna_common::Result;
use athenna_ioc::prelude::*;

use crate::{hash, key};

/// Stops the application when `APP_KEY`, or one of `APP_PREVIOUS_KEYS`, is set but cannot be
/// used, such as a key with less than 32 bytes, or when the cost of [`Hashing`](crate::Hashing)
/// cannot be used. An empty `APP_KEY` only fails when something
/// is encrypted or signed, so an application that never does it does not need one.
///
/// The boot of the application runs it. A project never uses it.
///
/// # Examples
///
/// ```
/// use athenna_crypt::CryptProvider;
/// use athenna_ioc::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// athenna_config::Env::set("APP_KEY", "short");
///
/// assert!(CryptProvider.register().await.is_err());
/// # }
/// ```
#[provider]
#[derive(Debug, Clone, Copy)]
pub struct CryptProvider;

impl Provider for CryptProvider {
    async fn register(&self) -> Result<()> {
        key::check()?;
        hash::check_config()?;

        Ok(())
    }
}
