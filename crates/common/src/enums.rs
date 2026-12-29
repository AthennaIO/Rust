use std::borrow::Cow;
use std::fmt;
use std::marker::PhantomData;

use serde::de::{Error as _, Expected, Unexpected};
use serde::{Deserialize, Deserializer};

use crate::{CommonError, random};

/// The values of an enum, and the text of each one.
///
/// Do not write this by hand: `#[derive(Enum)]` does it. The enum also needs `Clone`
/// and `Copy`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// #[derive(Debug, Clone, Copy, PartialEq, Enum)]
/// pub enum DepositMode {
///     Percentage,
///     Fixed,
/// }
///
/// assert_eq!(DepositMode::Fixed.as_str(), "fixed");
/// assert_eq!("percentage".parse(), Ok(DepositMode::Percentage));
/// ```
pub trait Enum: Copy + 'static {
    /// Every value, in the order they were written.
    const VALUES: &'static [Self];

    /// The name of every value in the code, in the order they were written.
    const KEYS: &'static [&'static str];

    /// Get the text of this value, the same that goes to the database and to JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// #[derive(Clone, Copy, Enum)]
    /// enum Status { WaitingPayment }
    ///
    /// assert_eq!(Status::WaitingPayment.as_str(), "waiting_payment");
    /// ```
    fn as_str(&self) -> &'static str;

    /// List every value, such as the options of a form.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// #[derive(Debug, Clone, Copy, PartialEq, Enum)]
    /// enum Status { Pending, Paid }
    ///
    /// assert_eq!(Status::values(), [Status::Pending, Status::Paid]);
    /// ```
    fn values() -> &'static [Self] {
        Self::VALUES
    }

    /// List the names that the values have in the code.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// #[derive(Clone, Copy, Enum)]
    /// enum Status { Pending, Paid }
    ///
    /// assert_eq!(Status::keys(), ["Pending", "Paid"]);
    /// ```
    fn keys() -> &'static [&'static str] {
        Self::KEYS
    }

    /// List every name together with its value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// #[derive(Debug, Clone, Copy, PartialEq, Enum)]
    /// enum Status { Pending, Paid }
    ///
    /// assert_eq!(Status::entries(), [("Pending", Status::Pending), ("Paid", Status::Paid)]);
    /// ```
    fn entries() -> Vec<(&'static str, Self)> {
        Self::KEYS
            .iter()
            .copied()
            .zip(Self::VALUES.iter().copied())
            .collect()
    }

    /// Get one of the names by chance.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// #[derive(Clone, Copy, Enum)]
    /// enum Status { Pending, Paid }
    ///
    /// assert!(Status::keys().contains(&Status::random_key()));
    /// ```
    fn random_key() -> &'static str {
        Self::KEYS[random::index(Self::KEYS.len())]
    }

    /// Get one of the values by chance. Useful in the factories of the tests.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// #[derive(Debug, Clone, Copy, PartialEq, Enum)]
    /// enum Status { Pending, Paid }
    ///
    /// assert!(Status::values().contains(&Status::random_value()));
    /// ```
    fn random_value() -> Self {
        Self::VALUES[random::index(Self::VALUES.len())]
    }
}

#[doc(hidden)]
pub fn parse_enum<T: Enum>(text: &str) -> Result<T, CommonError> {
    let found = T::VALUES
        .iter()
        .copied()
        .find(|value| value.as_str() == text);

    found.ok_or_else(|| CommonError::UnknownValue {
        value: text.to_string(),
        allowed: T::VALUES
            .iter()
            .map(T::as_str)
            .collect::<Vec<_>>()
            .join(", "),
    })
}

#[doc(hidden)]
pub fn deserialize_enum<'de, T: Enum, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<T, D::Error> {
    let text = Cow::<str>::deserialize(deserializer)?;

    // `invalid_value` lets the format decide whether to show the text: the
    // configuration does not, because it may be a secret.
    parse_enum(&text)
        .map_err(|_| D::Error::invalid_value(Unexpected::Str(&text), &OneOf::<T>::new()))
}

/// What an enum accepts, for the errors of serde.
struct OneOf<T>(PhantomData<T>);

impl<T> OneOf<T> {
    fn new() -> Self {
        Self(PhantomData)
    }
}

impl<T: Enum> Expected for OneOf<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let values: Vec<_> = T::VALUES.iter().map(T::as_str).collect();

        write!(formatter, "one of: {}", values.join(", "))
    }
}
