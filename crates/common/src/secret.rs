use std::cell::Cell;
use std::fmt::{self, Debug, Display, Formatter};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

const HIDDEN: &str = "***";

thread_local! {
    static EXPOSED: Cell<bool> = const { Cell::new(false) };
}

/// Run `run` with the secrets written with their real values in JSON, only in this
/// thread. The configuration uses it to keep the values it read, so `Config::set` can
/// change one value of a section without losing the others. What it writes never
/// leaves the process.
#[doc(hidden)]
pub fn with_exposed_secrets<R>(run: impl FnOnce() -> R) -> R {
    /// Puts back the previous mode, even if `run` panics.
    struct Restore(bool);

    impl Drop for Restore {
        fn drop(&mut self) {
            EXPOSED.with(|exposed| exposed.set(self.0));
        }
    }

    let _restore = Restore(EXPOSED.with(|exposed| exposed.replace(true)));

    run()
}

/// A value that must never appear in a log, such as a password or the key of an API.
///
/// It is always written as `***`: with `{}`, with `{:?}` and in JSON. To use the real
/// value, ask for it with [`expose`](Secret::expose), which is easy to find in a
/// review.
///
/// Do not save it to read later, in a cache or a queue for example: what is saved is
/// `***`, and the value is lost. Encrypt it instead.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// #[derive(Debug)]
/// struct Payment {
///     order: u32,
///     api_key: Secret<String>,
/// }
///
/// let payment = Payment { order: 10, api_key: Secret::from("sk_live_123") };
///
/// assert_eq!(format!("{payment:?}"), "Payment { order: 10, api_key: *** }");
/// assert_eq!(payment.api_key.expose(), "sk_live_123");
/// ```
#[derive(Clone, Default)]
pub struct Secret<T>(T);

impl<T> Secret<T> {
    /// Protect a value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let pin = Secret::new(1234);
    ///
    /// assert_eq!(pin.to_string(), "***");
    /// ```
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// Read the real value. Do it only at the moment it is used.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let key = Secret::from("sk_live_123");
    /// let header = format!("Bearer {}", key.expose());
    ///
    /// assert_eq!(header, "Bearer sk_live_123");
    /// ```
    pub fn expose(&self) -> &T {
        &self.0
    }
}

// Not for every type: with it, the compiler would not know if `Secret::from("...")` is a
// `Secret<String>` or a `Secret<&str>`.
impl From<String> for Secret<String> {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for Secret<String> {
    fn from(value: &str) -> Self {
        Self(value.to_string())
    }
}

impl<T> Debug for Secret<T> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(HIDDEN)
    }
}

impl<T> Display for Secret<T> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(HIDDEN)
    }
}

impl<T: Serialize> Serialize for Secret<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match EXPOSED.with(Cell::get) {
            true => self.0.serialize(serializer),
            false => serializer.serialize_str(HIDDEN),
        }
    }
}

/// Reading is allowed, so a configuration can have secrets.
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Secret<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        T::deserialize(deserializer).map(Self)
    }
}
