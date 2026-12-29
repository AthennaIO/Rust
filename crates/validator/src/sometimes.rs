/// A field that may be missing, apart from `null`: for a change of only some fields.
///
/// With `Sometimes<Option<T>>`, a missing field is [`Sometimes::Missing`], `null` is
/// `Present(None)`, and a value is `Present(Some(value))`. So an update may clear a field
/// with `null` and leave alone the fields it did not send. With a `T` that is not an
/// `Option`, `null` is also `Missing`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_validator::prelude::*;
///
/// #[derive(Debug, Validate)]
/// pub struct UpdateUser {
///     pub name: Sometimes<String>,
///     pub phone: Sometimes<Option<String>>,
/// }
///
/// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
/// let update = UpdateUser::validate(json!({ "phone": null })).await?;
///
/// assert!(update.name.is_missing());
/// assert_eq!(update.phone, Sometimes::Present(None));
/// # Ok::<(), Exception>(())
/// # })?;
/// # Ok::<(), Exception>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Sometimes<T> {
    /// The field did not come.
    #[default]
    Missing,
    /// The field came with this value.
    Present(T),
}

impl<T> Sometimes<T> {
    /// The field did not come.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::Sometimes;
    ///
    /// assert!(Sometimes::<u8>::Missing.is_missing());
    /// ```
    pub const fn is_missing(&self) -> bool {
        matches!(self, Self::Missing)
    }

    /// The field came.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::Sometimes;
    ///
    /// assert!(Sometimes::Present(7).is_present());
    /// ```
    pub const fn is_present(&self) -> bool {
        matches!(self, Self::Present(_))
    }

    /// The value, when the field came.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::Sometimes;
    ///
    /// assert_eq!(Sometimes::Present(7).present(), Some(&7));
    /// assert_eq!(Sometimes::<u8>::Missing.present(), None);
    /// ```
    pub const fn present(&self) -> Option<&T> {
        match self {
            Self::Present(value) => Some(value),
            Self::Missing => None,
        }
    }

    /// The value as an `Option`, when the difference does not matter anymore.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::Sometimes;
    ///
    /// assert_eq!(Sometimes::Present(7).into_option(), Some(7));
    /// ```
    pub fn into_option(self) -> Option<T> {
        match self {
            Self::Present(value) => Some(value),
            Self::Missing => None,
        }
    }
}

impl<T> From<Option<T>> for Sometimes<T> {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Missing, Self::Present)
    }
}
