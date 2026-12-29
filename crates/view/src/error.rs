use athenna_common::{Enum, Error, Exception};

use crate::template::TemplateError;

/// What can go wrong with a view.
///
/// A mistake in a template, of its syntax or found while rendering it, is
/// [`ViewError::Template`], with the file and the line. The messages never have the data
/// of a render.
///
/// # Examples
///
/// ```
/// use athenna_view::ViewError;
///
/// let error = ViewError::NotFound { name: "emails/welcome".into() };
///
/// assert_eq!(error.to_string(), "the view `emails/welcome` cannot be found");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum ViewError {
    /// No template has the name: no file in the disks of views and no template created in
    /// memory.
    #[error("the view `{name}` cannot be found")]
    #[exception(
        code = "E_NOT_FOUND",
        help = "Create the file in a disk of views, as `resources/views`, or create the template with `View::create_template()`. A name of a disk comes before `::`, as `admin::users`."
    )]
    NotFound {
        /// The name, as `emails/welcome` or `admin::users`.
        name: String,
    },

    /// `View::create_component()` with a name that is already in use.
    #[error("the component `{name}` already exists")]
    #[exception(
        code = "E_EXIST_COMPONENT",
        help = "Remove it first with `View::remove_component()`, or use `View::create_template()`, which replaces it."
    )]
    AlreadyExists {
        /// The name of the component.
        name: String,
    },

    /// A mistake in a template, as `Cannot read properties of undefined (reading 'name')`.
    #[error("{message} ({filename}:{line}:{column})")]
    #[exception(
        code = "E_TEMPLATE",
        help = "Fix the template at the line of the error."
    )]
    Template {
        /// What is wrong.
        message: String,
        /// The file of the template, as `/app/resources/views/emails/welcome.edge`. A text
        /// rendered with `View::render_raw()` is `eval.edge`.
        filename: String,
        /// The line, from 1.
        line: usize,
        /// The column, from 0.
        column: usize,
    },

    /// The data of a render is not an object, or cannot be written as JSON.
    #[error("the data of a view {reason}")]
    #[exception(
        code = "E_VIEW_DATA",
        help = "Pass a struct that derives `Serialize`, a map, `json!({{ ... }})`, or `()` for no data."
    )]
    Data {
        /// What is wrong with it, without its values.
        reason: String,
    },

    /// A file of a template cannot be read.
    #[error("the file `{path}` cannot be read: {reason}")]
    #[exception(
        code = "E_VIEW_READ",
        help = "Check the path of the file and its permissions."
    )]
    Read {
        /// The path of the file.
        path: String,
        /// Why it cannot be read.
        reason: String,
    },

    /// A template rendered with [`Render::safe()`](crate::Render::safe) uses something that
    /// is not in its list, or passed one of its limits. [`View::validate_safe()`] gives the
    /// same error without rendering.
    ///
    /// [`View::validate_safe()`]: crate::View::validate_safe
    #[error("{message} (line {line})")]
    #[exception(
        status = 422,
        code = "E_SAFE_TEMPLATE",
        help = "This exception is thrown when a template rendered with `.safe()` uses something that is not in its list. Read the documentation of `Render::safe()` to see everything that is accepted."
    )]
    SafeTemplate {
        /// Why the template was not rendered.
        reason: SafeTemplateReason,
        /// What is wrong, as `"repeat()" cannot be used in this template`.
        message: String,
        /// The line of the template with the problem, from 1.
        line: usize,
        /// What was not accepted, as `@eval`, `repeat()` or `constructor`.
        subject: Option<String>,
    },

    /// A render with `.await` that waits for an async function stopped before its end,
    /// because the runtime of Tokio shut down.
    #[error("the render of a view stopped, as its runtime shut down")]
    #[exception(
        code = "E_VIEW_STOPPED",
        help = "Keep the runtime of Tokio running until the render ends."
    )]
    Stopped,
}

impl From<TemplateError> for ViewError {
    fn from(error: TemplateError) -> Self {
        ViewError::Template {
            message: error.message,
            filename: error.filename.to_string(),
            line: error.line,
            column: error.column,
        }
    }
}

/// Why [`Render::safe()`](crate::Render::safe) did not render a template, in
/// [`ViewError::SafeTemplate`].
///
/// # Examples
///
/// ```
/// use athenna_view::prelude::*;
/// use athenna_view::SafeTemplateReason;
///
/// let error = View::validate_safe("{{ name.repeat(10) }}");
///
/// assert!(matches!(
///     error,
///     Err(ViewError::SafeTemplate { reason: SafeTemplateReason::Forbidden, line: 1, .. })
/// ));
/// assert_eq!(SafeTemplateReason::Forbidden.to_string(), "forbidden");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum SafeTemplateReason {
    /// The template cannot be read.
    Syntax,
    /// It uses something that is not in the list of [`Render::safe()`](crate::Render::safe).
    Forbidden,
    /// It is too long, runs for too long or writes too much.
    Limit,
    /// The template is fine, but the data lacks a value it reads.
    Value,
}
