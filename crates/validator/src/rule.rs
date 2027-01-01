use std::future::Future;

use std::sync::Arc;

use athenna_common::{Result, Value};

use crate::context::{Context, Segment, join};

/// A rule of the project, for a check that the rules of the validator do not do.
///
/// Use it with `#[validate(use(...))]` on a field, which receives the value already read,
/// or on the struct, which receives the whole struct. Report the problems with
/// [`Field::report`]. Return an error only when the rule cannot run, as when the
/// database is down: the validation stops and returns that error instead of a `422`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_validator::prelude::*;
///
/// struct Slug;
///
/// impl ValidationRule<String> for Slug {
///     async fn validate(&self, value: &String, field: &mut Field) -> Result<()> {
///         if !value.chars().all(|char| char.is_ascii_lowercase() || char == '-') {
///             field.report("slug", "The {{ field }} field must be a slug");
///         }
///
///         Ok(())
///     }
/// }
///
/// #[derive(Debug, Validate)]
/// pub struct CreatePost {
///     #[validate(use(Slug))]
///     pub slug: String,
/// }
///
/// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
/// let error = CreatePost::validate(json!({ "slug": "Hello World" })).await.unwrap_err();
///
/// assert_eq!(error.details[0]["message"], "The slug field must be a slug");
/// # Ok::<(), Exception>(())
/// # })?;
/// # Ok::<(), Exception>(())
/// ```
pub trait ValidationRule<T>: Send + Sync {
    /// Check the value, and report the problems on `field`.
    ///
    /// # Errors
    ///
    /// Fails when the rule cannot run. Report the problems of the value instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_validator::prelude::*;
    ///
    /// struct MaxWords(usize);
    ///
    /// impl ValidationRule<String> for MaxWords {
    ///     async fn validate(&self, value: &String, field: &mut Field) -> Result<()> {
    ///         if value.split_whitespace().count() > self.0 {
    ///             field.report("max_words", "The {{ field }} field has too many words");
    ///         }
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// #[derive(Debug, Validate)]
    /// pub struct CreatePost {
    ///     #[validate(use(MaxWords(3)))]
    ///     pub title: String,
    /// }
    ///
    /// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
    /// let error = CreatePost::validate(json!({ "title": "One two three four" })).await.unwrap_err();
    ///
    /// assert_eq!(error.details[0]["rule"], "max_words");
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    fn validate(&self, value: &T, field: &mut Field) -> impl Future<Output = Result<()>> + Send;
}

/// The field that a [`ValidationRule`] checks: its name, its siblings and its problems.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_validator::prelude::*;
///
/// struct AfterStart;
///
/// impl ValidationRule<u32> for AfterStart {
///     async fn validate(&self, value: &u32, field: &mut Field) -> Result<()> {
///         let start = field.get("start").and_then(Value::as_u64).unwrap_or(0);
///
///         if u64::from(*value) <= start {
///             field.report("after_start", "The {{ field }} field must come after the start");
///         }
///
///         Ok(())
///     }
/// }
/// ```
pub struct Field {
    root: Arc<Value>,
    /// The path of the object around the field.
    parent: Vec<Segment>,
    /// The path of the field, or of the struct for a rule of the struct.
    path: Vec<Segment>,
    reports: Vec<(Vec<Segment>, String, String)>,
}

impl Field {
    #[doc(hidden)]
    pub fn new(cx: &Context) -> Self {
        let path = cx.segments().to_vec();
        let parent = path[..path.len().saturating_sub(1)].to_vec();

        Self {
            root: cx.root(),
            parent,
            path,
            reports: Vec::new(),
        }
    }

    #[doc(hidden)]
    pub fn of_struct(cx: &Context) -> Self {
        let path = cx.segments().to_vec();

        Self {
            root: cx.root(),
            parent: path.clone(),
            path,
            reports: Vec::new(),
        }
    }

    /// Give the problems reported to the validation.
    #[doc(hidden)]
    pub fn finish(self, cx: &mut Context) {
        for (path, rule, message) in self.reports {
            cx.report_at(&path, &rule, &message);
        }
    }

    /// The name of the field, as `city`. For a rule of the struct, the name of the struct
    /// in its parent.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_validator::prelude::*;
    ///
    /// struct Named;
    ///
    /// impl ValidationRule<String> for Named {
    ///     async fn validate(&self, _: &String, field: &mut Field) -> Result<()> {
    ///         assert_eq!(field.name(), "city");
    ///         Ok(())
    ///     }
    /// }
    /// ```
    pub fn name(&self) -> String {
        self.path.last().map(Segment::name).unwrap_or_default()
    }

    /// The path of the field, as `address.city` or `tags.2`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_validator::prelude::*;
    ///
    /// struct Pathed;
    ///
    /// impl ValidationRule<String> for Pathed {
    ///     async fn validate(&self, _: &String, field: &mut Field) -> Result<()> {
    ///         assert_eq!(field.path(), "address.city");
    ///         Ok(())
    ///     }
    /// }
    /// ```
    pub fn path(&self) -> String {
        join(&self.path)
    }

    /// The JSON of another field of the same object, as it came.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_validator::prelude::*;
    ///
    /// struct SameCountry;
    ///
    /// impl ValidationRule<String> for SameCountry {
    ///     async fn validate(&self, value: &String, field: &mut Field) -> Result<()> {
    ///         if field.get("country") != Some(&json!(value)) {
    ///             field.report("same_country", "The {{ field }} field must be the country");
    ///         }
    ///         Ok(())
    ///     }
    /// }
    /// ```
    pub fn get(&self, field: &str) -> Option<&Value> {
        let mut value: &Value = &self.root;

        for segment in &self.parent {
            value = match segment {
                Segment::Field(name) => value.get(*name)?,
                Segment::Key(key) => value.get(key)?,
                Segment::Index(index) => value.get(*index)?,
            };
        }

        value.get(field)
    }

    /// Report a problem of the field. The message may use `{{ field }}`, and the config
    /// may replace it with the key of the rule.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_validator::prelude::*;
    ///
    /// struct Even;
    ///
    /// impl ValidationRule<u32> for Even {
    ///     async fn validate(&self, value: &u32, field: &mut Field) -> Result<()> {
    ///         if value % 2 != 0 {
    ///             field.report("even", "The {{ field }} field must be even");
    ///         }
    ///         Ok(())
    ///     }
    /// }
    /// ```
    pub fn report(&mut self, rule: &str, message: &str) {
        self.reports
            .push((self.path.clone(), rule.to_string(), message.to_string()));
    }

    /// Report a problem of another field of the same object, as the confirmation of a
    /// password.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_validator::prelude::*;
    ///
    /// #[derive(Debug, Validate)]
    /// #[validate(use(Dates))]
    /// pub struct Trip {
    ///     pub start: u32,
    ///     pub end: u32,
    /// }
    ///
    /// struct Dates;
    ///
    /// impl ValidationRule<Trip> for Dates {
    ///     async fn validate(&self, trip: &Trip, field: &mut Field) -> Result<()> {
    ///         if trip.end < trip.start {
    ///             field.report_on("end", "after_start", "The {{ field }} field must come after the start");
    ///         }
    ///         Ok(())
    ///     }
    /// }
    ///
    /// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
    /// let error = Trip::validate(json!({ "start": 10, "end": 5 })).await.unwrap_err();
    ///
    /// assert_eq!(error.details[0]["field"], "end");
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn report_on(&mut self, field: &str, rule: &str, message: &str) {
        let mut path = self.parent.clone();

        path.push(Segment::Key(field.to_string()));
        self.reports
            .push((path, rule.to_string(), message.to_string()));
    }
}
