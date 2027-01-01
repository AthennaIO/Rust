use athenna_common::{Error, Exception, Value};
use serde::Serialize;

/// The data did not pass the rules. Its status is `422`.
///
/// It has every problem found, with the path of each field, so a form may show all of
/// them at once. Create one by hand when a check only your code can do fails.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_validator::ValidationError;
///
/// let error = ValidationError::field("phone", "The phone must have only digits").rule("phone");
/// let exception = Exception::from(error);
///
/// assert_eq!(exception.status, 422);
/// assert_eq!(exception.code, "E_VALIDATION_ERROR");
/// assert_eq!(exception.details[0]["field"], "phone");
/// ```
#[derive(Debug, Clone, PartialEq, Error, Exception)]
#[error("Validation failure")]
#[exception(status = 422, code = "E_VALIDATION_ERROR")]
pub struct ValidationError {
    /// The problems, in the order they were found.
    #[exception(details)]
    pub errors: Vec<FieldError>,
}

/// One problem of a [`ValidationError`].
///
/// # Examples
///
/// ```
/// use athenna_validator::FieldError;
///
/// let error = FieldError::new("tags.2", "The 2 field must be a string").rule("string");
///
/// assert_eq!(error.index, Some(2));
/// ```
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldError {
    /// The text for who sent the data.
    pub message: String,
    /// The id of the rule that failed, as `required` or `max_length`.
    pub rule: String,
    /// The path of the field, as `address.city` or `tags.2`.
    pub field: String,
    /// The position, when the field is an item of a list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<usize>,
    /// The values of the rule, as `{ "max": 60 }`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<Value>,
}

impl ValidationError {
    /// A failure with one problem, in the rule `custom`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::ValidationError;
    ///
    /// let error = ValidationError::field("email", "The email is taken");
    ///
    /// assert_eq!(error.errors[0].rule, "custom");
    /// ```
    pub fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            errors: vec![FieldError::new(field, message)],
        }
    }

    /// Change the rule of the last problem.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::ValidationError;
    ///
    /// let error = ValidationError::field("email", "The email is taken").rule("unique");
    ///
    /// assert_eq!(error.errors[0].rule, "unique");
    /// ```
    #[must_use]
    pub fn rule(mut self, rule: impl Into<String>) -> Self {
        if let Some(last) = self.errors.last_mut() {
            last.rule = rule.into();
        }

        self
    }

    /// Add one more problem.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::ValidationError;
    ///
    /// let error = ValidationError::field("email", "The email is taken")
    ///     .and("phone", "The phone is taken")
    ///     .rule("unique");
    ///
    /// assert_eq!(error.errors.len(), 2);
    /// ```
    #[must_use]
    pub fn and(mut self, field: impl Into<String>, message: impl Into<String>) -> Self {
        self.errors.push(FieldError::new(field, message));
        self
    }
}

impl FieldError {
    /// A problem of a field, in the rule `custom`. A path that ends with a number, as
    /// `tags.2`, is an item of a list.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::FieldError;
    ///
    /// let error = FieldError::new("name", "The name is reserved");
    ///
    /// assert_eq!(error.index, None);
    /// ```
    pub fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        let field = field.into();
        let index = field
            .rsplit('.')
            .next()
            .and_then(|last| last.parse().ok())
            .filter(|_| field.contains('.'));

        Self {
            message: message.into(),
            rule: "custom".into(),
            field,
            index,
            meta: None,
        }
    }

    /// Change the rule.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::FieldError;
    ///
    /// assert_eq!(FieldError::new("name", "Taken").rule("unique").rule, "unique");
    /// ```
    #[must_use]
    pub fn rule(mut self, rule: impl Into<String>) -> Self {
        self.rule = rule.into();
        self
    }

    /// Add the values of the rule, which the message may use as `{{ max }}`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::json;
    /// use athenna_validator::FieldError;
    ///
    /// let error = FieldError::new("name", "Too long").meta(json!({ "max": 60 }));
    ///
    /// assert_eq!(error.meta, Some(json!({ "max": 60 })));
    /// ```
    #[must_use]
    pub fn meta(mut self, meta: Value) -> Self {
        self.meta = Some(meta);
        self
    }
}

impl From<FieldError> for ValidationError {
    fn from(error: FieldError) -> Self {
        Self {
            errors: vec![error],
        }
    }
}
