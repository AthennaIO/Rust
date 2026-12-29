use athenna_common::{Error, Exception};

/// What can go wrong with a cache.
///
/// The messages have the key and the names of the stores and drivers, never a value of the
/// cache, the URL of Redis or its password.
///
/// # Examples
///
/// ```
/// use athenna_cache::CacheError;
///
/// let error = CacheError::NotConfigured { store: "files".into() };
///
/// assert_eq!(error.to_string(), "the store `files` is not in the configuration `cache.stores`");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum CacheError {
    /// The store is not in `cache.stores`.
    #[error("the store `{store}` is not in the configuration `cache.stores`")]
    #[exception(
        code = "E_NOT_IMPLEMENTED_CONFIG_ERROR",
        help = "Add the store to `cache.stores` in the configuration of cache."
    )]
    NotConfigured {
        /// The name of the store.
        store: String,
    },

    /// A store uses a driver that does not exist.
    #[error("the driver `{driver}` does not exist")]
    #[exception(
        code = "E_NOT_FOUND_DRIVER_ERROR",
        help = "Use `memory`, turn on the feature `redis` for `redis`, or create the driver with `StoreFactory::create_driver()`."
    )]
    DriverNotFound {
        /// The name of the driver.
        driver: String,
    },

    /// The driver of the store cannot do this, as a lock of a driver of the project that
    /// does not release locks.
    #[error("the driver `{driver}` does not implement `{method}`")]
    #[exception(
        code = "E_NOT_IMPLEMENTED_DRIVER_METHOD_ERROR",
        help = "Use a driver that implements it, or implement it in your driver."
    )]
    NotSupported {
        /// The name of the driver.
        driver: String,
        /// The name of the method.
        method: &'static str,
    },

    /// An option of the store cannot be used, as a URL of Redis that is not a URL.
    #[error("the option `{option}` of the store `{store}` is not valid: {reason}")]
    #[exception(help = "Fix the option in `cache.stores`.")]
    InvalidOption {
        /// The name of the store.
        store: String,
        /// The name of the option.
        option: &'static str,
        /// Why it cannot be used, without its value.
        reason: String,
    },

    /// The value of the key does not convert to the type asked, as after a deploy that
    /// changed the struct. `remember()` treats it as a miss and runs its function again.
    #[error(r#"the value of the key "{key}" does not convert to the type asked"#)]
    #[exception(help = "Read it with the type that wrote it, or delete the key.")]
    Decode {
        /// The key.
        key: String,
    },

    /// The value cannot become JSON, as a map whose keys are not texts.
    #[error(r#"the value of the key "{key}" cannot be written as JSON"#)]
    #[exception(help = "Use a value that `serde_json` can write.")]
    Encode {
        /// The key.
        key: String,
    },

    /// Another owner held the lock for all the time that `block()` waited.
    #[error(r#"the lock "{name}" was not acquired in time"#)]
    #[exception(
        status = 423,
        code = "E_LOCK_TIMEOUT_ERROR",
        help = "Wait longer with `block()`, or try again later."
    )]
    LockTimeout {
        /// The name of the lock.
        name: String,
    },

    /// Redis failed, or could not be reached.
    #[error("Redis failed: {reason}")]
    #[exception(code = "E_REDIS_ERROR")]
    Redis {
        /// What Redis or the connection said.
        reason: String,
    },

    /// A driver of the project failed.
    #[error("the driver `{driver}` failed: {reason}")]
    #[exception(code = "E_CACHE_DRIVER_ERROR")]
    Driver {
        /// The name of the driver.
        driver: String,
        /// What went wrong.
        reason: String,
    },
}
