use std::future::Future;
use std::sync::Arc;

use athenna_common::{Result, Value};
use schemars::JsonSchema;

use crate::context::Context;

/// A struct read from JSON with its rules. Write it with `#[derive(Validate)]`.
///
/// Every `Validate` is also a `JsonSchema` of schemars, so the documentation of an API
/// describes the same rules that the validation checks.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_validator::prelude::*;
///
/// #[derive(Debug, Validate)]
/// pub struct CreateTag {
///     #[validate(max_length(20))]
///     pub name: String,
/// }
///
/// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
/// let error = CreateTag::validate(json!({ "name": 7 })).await.unwrap_err();
///
/// assert_eq!(error.status, 422);
/// assert_eq!(error.details[0]["rule"], "string");
/// # Ok::<(), Exception>(())
/// # })?;
/// # Ok::<(), Exception>(())
/// ```
pub trait Validate: JsonSchema + Sized + Send {
    /// Read the data, check every rule and return the struct, or all the problems at once.
    ///
    /// # Errors
    ///
    /// Fails with a [`ValidationError`](crate::ValidationError), status `422`, with every
    /// problem found. A rule of the project that cannot run, as when the database is down,
    /// fails with its own error.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_validator::prelude::*;
    ///
    /// #[derive(Debug, Validate)]
    /// pub struct Login {
    ///     #[validate(email)]
    ///     pub email: String,
    ///     pub password: Password,
    /// }
    ///
    /// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
    /// let error = Login::validate(json!({ "email": "ana" })).await.unwrap_err();
    ///
    /// assert_eq!(error.details.len(), 2);
    /// assert_eq!(error.details[1]["message"], "The password field must be defined");
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    fn validate(data: Value) -> impl Future<Output = Result<Self>> + Send {
        async move { Self::__validate_shared(Arc::new(data)).await }
    }

    /// Read `Self` from data that others keep too, without a copy of it.
    #[doc(hidden)]
    fn __validate_shared(data: Arc<Value>) -> impl Future<Output = Result<Self>> + Send {
        async move {
            let mut cx = Context::new(Arc::clone(&data));
            let value = Self::__validate_at(&data, &mut cx).await;

            cx.finish(value)
        }
    }

    #[doc(hidden)]
    fn __validate_at<'a>(
        value: &'a Value,
        cx: &'a mut Context,
    ) -> impl Future<Output = Option<Self>> + Send + 'a;

    #[doc(hidden)]
    fn __fields(fields: &mut Vec<&'static str>);

    /// The JSON of a value that was read: its fields, after their rules, as `trim`, and with
    /// their types, as `"3"` read as `3`. A field that only serde reads keeps the JSON of
    /// `raw`, the data it was read from. A key the struct does not have stays out.
    #[doc(hidden)]
    fn __to_value(&self, raw: &Value) -> Value {
        raw.clone()
    }
}
