use athenna_cache::CacheError;
use athenna_common::{Error, Exception};

use crate::Window;

/// What can go wrong with a throttle.
///
/// The messages have the keys and the ids of the targets, never their metadata.
///
/// # Examples
///
/// ```
/// use athenna_throttle::ThrottleError;
///
/// let error = ThrottleError::MissingRule { key: "example_api".into() };
///
/// assert_eq!(error.to_string(), "a target of the throttle `example_api` has no rule");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum ThrottleError {
    /// The throttle has no rule, and one of its targets has none either.
    #[error("a target of the throttle `{key}` has no rule")]
    #[exception(
        code = "E_MISSING_RULE_ERROR",
        help = "Add a rule to the throttle with `add_rule()`, which is used by the targets without rules of their own, or add one to each target."
    )]
    MissingRule {
        /// The key of the throttle.
        key: String,
    },

    /// The target has no rule for the window asked.
    #[error("the target `{key}` has no rule per {window}")]
    #[exception(
        code = "E_MISSING_WINDOW_ERROR",
        help = "Ask for a window that one of the rules of the target uses."
    )]
    WindowNotFound {
        /// The key of the target.
        key: String,
        /// The window asked.
        window: Window,
    },

    /// The targets of the throttle do not have the same type of metadata.
    #[error("the targets of the throttle `{key}` have different types of metadata")]
    #[exception(
        code = "E_MIXED_METADATA_ERROR",
        help = "Give every target the same type of metadata. An enum may hold different services."
    )]
    MixedMetadata {
        /// The key of the throttle.
        key: String,
    },

    /// The target was created with `Target::new()`, so it has no counters yet.
    #[error("the target `{id}` does not belong to a throttle")]
    #[exception(
        code = "E_TARGET_NOT_BOUND_ERROR",
        help = "Use the target that `schedule()` gives, or the one that `get_target()` returns."
    )]
    NotBound {
        /// The id of the target.
        id: String,
    },

    /// The reset is more than 365 days ahead, as when a date is read as a number of
    /// seconds.
    #[error("the reset of the target `{key}` is more than 365 days ahead")]
    #[exception(
        code = "E_RESET_TOO_FAR_ERROR",
        help = "Check the header that gave the reset: it may be a date, or in milliseconds."
    )]
    ResetTooFar {
        /// The key of the target.
        key: String,
    },

    /// The call would wait longer than the timeout of the throttle: for its turn, for a rule
    /// or for the lock of the counters. It was not counted.
    #[error("the call of the throttle `{key}` would wait longer than its timeout")]
    #[exception(
        status = 504,
        code = "E_THROTTLE_TIMEOUT_ERROR",
        help = "Raise the `timeout()` of the throttle, or `throttle.timeout` in the config, or add targets."
    )]
    Timeout {
        /// The key of the throttle.
        key: String,
    },

    /// The work on the counters stopped before its end, as when the program shuts down.
    #[error("the counters of `{key}` were not changed: the work stopped before its end")]
    #[exception(code = "E_THROTTLE_INTERRUPTED_ERROR", help = "Try again.")]
    Interrupted {
        /// The key of the target.
        key: String,
    },

    /// The store of the counters failed. `schedule()` returns the error of the cache as it
    /// came, with its own status and code.
    #[error(transparent)]
    #[exception(
        code = "E_THROTTLE_STORE_ERROR",
        help = "Check the store of the throttle in `cache.stores`."
    )]
    Cache(#[from] CacheError),
}

impl ThrottleError {
    /// An error of the cache keeps its own status and code.
    pub(crate) fn into_exception(self) -> Exception {
        match self {
            Self::Cache(error) => Exception::from(error),
            error => Exception::from(error),
        }
    }
}
