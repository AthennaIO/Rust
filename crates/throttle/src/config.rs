use std::time::Duration;

use athenna_config::prelude::*;

/// The configuration of the throttles, in the section `throttle`.
///
/// Return it from a `#[config]` function to change it in the code. `THROTTLE_TIMEOUT`, in
/// seconds, sets the timeout, 5 minutes when it is not set.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_config::prelude::*;
/// use athenna_throttle::ThrottleConfig;
///
/// #[config]
/// fn throttle() -> ThrottleConfig {
///     ThrottleConfig {
///         timeout: 30.seconds(),
///     }
/// }
///
/// assert_eq!(Config::get::<ThrottleConfig>().timeout, 30.seconds());
/// ```
#[section("throttle")]
#[derive(Debug, Clone)]
pub struct ThrottleConfig {
    /// The most a call waits before its function runs, when its throttle has no
    /// `timeout()`. From `THROTTLE_TIMEOUT`, in seconds.
    #[env("THROTTLE_TIMEOUT", seconds, default = 300)]
    pub timeout: Duration,
}

impl Default for ThrottleConfig {
    /// The configuration of the environment, as when there is no `#[config]` function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::ThrottleConfig;
    /// use std::time::Duration;
    ///
    /// assert_eq!(ThrottleConfig::default().timeout, Duration::from_secs(300));
    /// ```
    fn default() -> Self {
        Self::from_env()
    }
}
