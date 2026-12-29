use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

/// A password received in the data. It never shows in `Debug` nor goes to JSON.
///
/// Read its text with [`Password::expose`], only to hash it or to check it.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_validator::prelude::*;
///
/// #[derive(Debug, Validate)]
/// pub struct SignUp {
///     #[validate(min_length(8))]
///     pub password: Password,
/// }
///
/// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
/// let sign_up = SignUp::validate(json!({ "password": "correct horse" })).await?;
///
/// assert_eq!(format!("{sign_up:?}"), "SignUp { password: *** }");
/// assert_eq!(sign_up.password.expose(), "correct horse");
/// # Ok::<(), Exception>(())
/// # })?;
/// # Ok::<(), Exception>(())
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    /// A password of a text.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::Password;
    ///
    /// let password = Password::new("correct horse");
    ///
    /// assert_eq!(password.expose(), "correct horse");
    /// ```
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The text of the password, to hash it or to check it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::Password;
    ///
    /// assert_eq!(Password::new("correct horse").expose().len(), 13);
    /// ```
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("***")
    }
}

impl JsonSchema for Password {
    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("Password")
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "format": "password", "writeOnly": true })
    }
}
