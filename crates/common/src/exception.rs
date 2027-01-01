use std::any::type_name;
use std::error::Error;
use std::fmt::{self, Debug, Display, Formatter};
use std::ops::{Deref, DerefMut};
use std::panic::Location;
use std::sync::Arc;

use serde::Serialize;
use serde_json::{Value, json};

// An `Arc`, so an `Exception` can be cloned, as a mock that fails each time it is called needs.
type Source = Arc<dyn Error + Send + Sync>;

/// The result of something that can fail with an [`Exception`].
///
/// It is the `Result` of Rust. Only the error may be left out, so `Result<User>`
/// and `Result<User, OtherError>` both work.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// fn find_name(id: u32) -> Result<String> {
///     if id == 0 {
///         return Err(Exception::new("there is no user 0").status(404));
///     }
///
///     Ok(format!("User {id}"))
/// }
///
/// assert!(find_name(1).is_ok());
/// ```
pub type Result<T, E = Exception> = std::result::Result<T, E>;

/// An error with what an application needs to answer and to investigate.
///
/// An error that is `Send` and `Sync` becomes an `Exception` with `?`, including the
/// ones from other libraries. Use [`original`](Exception::original) to get the first
/// error back, with its own type and values. An error inside a `Box` needs
/// [`from_box`](Exception::from_box).
///
/// To describe the errors of a project, prefer an enum with `#[derive(Exception)]`.
/// Use [`Exception::new`] for an error that happens in only one place.
///
/// A status of 500 or more means that something broke, so the application does not
/// show the message to who is using it. See [`ExceptionData`] for all the fields.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// fn read_age(text: &str) -> Result<u8> {
///     Ok(text.parse::<u8>()?)
/// }
///
/// let exception = read_age("ten").unwrap_err();
///
/// assert_eq!(exception.status, 500);
/// assert_eq!(exception.message, "invalid digit found in string");
/// ```
// It is a box because an error travels through every function that uses `?`, and a
// large one makes the successful path slower too.
#[derive(Clone)]
pub struct Exception(Box<ExceptionData>);

/// The fields of an [`Exception`]. Read them as `exception.status`.
#[derive(Clone)]
#[non_exhaustive]
pub struct ExceptionData {
    /// The HTTP status. It is 500 when nobody chose one.
    pub status: u16,
    /// A fixed text that identifies the problem, such as `E_BOOKING_TIME_TAKEN`.
    pub code: String,
    /// The type of the original error, such as `BookingError`.
    pub name: String,
    /// What happened.
    pub message: String,
    /// How to solve the problem.
    pub help: Option<String>,
    /// Each part of the problem, such as the fields of a form that are wrong.
    pub details: Vec<Value>,
    /// Anything else that helps to investigate, such as the answer of an API.
    pub other_infos: Option<Value>,
    /// The line of code where the error became an `Exception`.
    pub location: &'static Location<'static>,
    source: Option<Source>,
}

impl Exception {
    /// Create an error from a message, with status 500.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    ///
    /// let exception = Exception::new("this time is already taken")
    ///     .status(409)
    ///     .code("E_TIME_TAKEN");
    ///
    /// assert_eq!(exception.status, 409);
    /// ```
    #[track_caller]
    pub fn new(message: impl Into<String>) -> Self {
        Self(Box::new(ExceptionData {
            status: 500,
            code: "E_INTERNAL_SERVER".to_string(),
            name: "Exception".to_string(),
            message: message.into(),
            help: None,
            details: Vec::new(),
            other_infos: None,
            location: Location::caller(),
            source: None,
        }))
    }

    /// Create from an error that a library returns inside a `Box`, which `?` cannot
    /// convert.
    ///
    /// Call it inside a closure, as below, so the line of code it keeps is yours.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    ///
    /// type BoxedError = Box<dyn std::error::Error + Send + Sync>;
    ///
    /// fn library() -> Result<(), BoxedError> {
    ///     Err("no connection".into())
    /// }
    ///
    /// fn connect() -> Result<()> {
    ///     Ok(library().map_err(|error| Exception::from_box(error))?)
    /// }
    ///
    /// assert_eq!(connect().unwrap_err().message, "no connection");
    /// ```
    #[track_caller]
    pub fn from_box(error: Box<dyn Error + Send + Sync>) -> Self {
        Self::from_source(error, "Error".to_string())
    }

    /// Change the HTTP status.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let exception = Exception::new("user not found").status(404);
    ///
    /// assert_eq!(exception.status, 404);
    /// ```
    pub fn status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }

    /// Change the code that identifies the problem.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let exception = Exception::new("user not found").code("E_USER_NOT_FOUND");
    ///
    /// assert_eq!(exception.code, "E_USER_NOT_FOUND");
    /// ```
    pub fn code(mut self, code: impl Into<String>) -> Self {
        self.code = code.into();
        self
    }

    /// Change the message, and keep the original error.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let exception = Exception::new("card_declined").message("Your card was declined.");
    ///
    /// assert_eq!(exception.message, "Your card was declined.");
    /// ```
    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = message.into();
        self
    }

    /// Say how to solve the problem.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let exception = Exception::new("no connection").help("Check if the database is running.");
    ///
    /// assert_eq!(exception.help.as_deref(), Some("Check if the database is running."));
    /// ```
    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// List each part of the problem.
    ///
    /// A value that cannot become JSON is left out.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let exception = Exception::new("invalid form").details(["name is required"]);
    ///
    /// assert_eq!(exception.details, ["name is required"]);
    /// ```
    pub fn details(mut self, details: impl IntoIterator<Item = impl Serialize>) -> Self {
        self.details = details
            .into_iter()
            .filter_map(|detail| to_value(&detail))
            .collect();
        self
    }

    /// Add anything else that helps to investigate the problem.
    ///
    /// It goes to the logs, so do not put passwords or keys here. A value that cannot
    /// become JSON is left out.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let exception = Exception::new("payment failed").other_infos(json!({ "order": 10 }));
    ///
    /// assert_eq!(exception.other_infos, Some(json!({ "order": 10 })));
    /// ```
    pub fn other_infos(mut self, other_infos: impl Serialize) -> Self {
        self.other_infos = to_value(&other_infos);
        self
    }

    /// Get the original error back, when it has the type you ask for.
    ///
    /// Use it to read the values that a library puts in its own errors.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::num::{IntErrorKind, ParseIntError};
    ///
    /// use athenna_common::prelude::*;
    ///
    /// let exception = Exception::from("".parse::<u8>().unwrap_err());
    ///
    /// if let Some(error) = exception.original::<ParseIntError>() {
    ///     assert_eq!(error.kind(), &IntErrorKind::Empty);
    /// }
    /// ```
    pub fn original<E: Error + 'static>(&self) -> Option<&E> {
        self.source.as_ref()?.downcast_ref()
    }

    /// List the messages of the errors that caused this one, the closest first.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    ///
    /// #[derive(Debug, Error, Exception)]
    /// #[error("the age is not valid")]
    /// struct AgeError(#[from] std::num::ParseIntError);
    ///
    /// let error = "ten".parse::<u8>().unwrap_err();
    /// let exception = Exception::from(AgeError(error));
    ///
    /// assert_eq!(exception.causes(), ["invalid digit found in string"]);
    /// ```
    pub fn causes(&self) -> Vec<String> {
        std::iter::successors(self.first_cause(), |&error| error.source())
            .map(ToString::to_string)
            .collect()
    }

    /// The message is usually the one of the error it wraps, so the first cause is the
    /// source of that error. When the message was replaced, as by `with_message()`, the
    /// error it wraps is the first cause, so its text is not lost.
    fn first_cause(&self) -> Option<&(dyn Error + 'static)> {
        let source: &(dyn Error + 'static) = self.source.as_deref()?;

        if source.to_string() == self.message {
            source.source()
        } else {
            Some(source)
        }
    }

    /// Convert to JSON, without the line of code and the causes.
    ///
    /// It has the message, and the help, the details and the other information when they
    /// have something. Before sending it to who uses the application, check the status:
    /// from 500 on, they may show something that is internal.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    ///
    /// let exception = Exception::new("user not found").status(404).code("E_NOT_FOUND");
    ///
    /// assert_eq!(
    ///     exception.to_json(),
    ///     json!({
    ///         "status": 404,
    ///         "code": "E_NOT_FOUND",
    ///         "name": "Exception",
    ///         "message": "user not found",
    ///     })
    /// );
    /// ```
    pub fn to_json(&self) -> Value {
        let mut json = json!({
            "status": self.status,
            "code": self.code,
            "name": self.name,
            "message": self.message,
        });

        if let Some(help) = &self.help {
            json["help"] = json!(help);
        }

        if !self.details.is_empty() {
            json["details"] = json!(self.details);
        }

        if let Some(other_infos) = &self.other_infos {
            json["other_infos"] = other_infos.clone();
        }

        json
    }

    /// Convert to JSON with everything, to write in a log.
    ///
    /// It adds the line of code and the causes to [`to_json`](Exception::to_json). Do
    /// not send it to who uses the application.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    ///
    /// let json = Exception::new("no connection").to_log();
    ///
    /// assert!(json["location"].as_str().is_some_and(|line| line.contains(".rs:")));
    /// ```
    pub fn to_log(&self) -> Value {
        let mut json = self.to_json();
        let causes = self.causes();

        json["location"] = json!(self.location.to_string());

        if !causes.is_empty() {
            json["causes"] = json!(causes);
        }

        json
    }

    /// Convert to a standard error, for libraries that ask for a `std::error::Error`.
    ///
    /// `Exception` cannot be one, because Rust would not let `?` convert the other
    /// errors into it. Converting the result back gives the same `Exception`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    ///
    /// let error = Exception::new("no connection").into_error();
    ///
    /// assert_eq!(error.to_string(), "no connection");
    /// ```
    pub fn into_error(self) -> impl Error + Send + Sync + 'static {
        StandardError(self)
    }

    /// Write the error with colors, to show in the terminal: the code, the message, the
    /// details, the other information, the help, the line of code and the causes.
    ///
    /// Texts can be painted with the templates of [`Color::apply`](crate::Color::apply).
    /// It shows internal information, so never send it to who uses the application.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    ///
    /// let exception = Exception::new("the port ({yellow} 3000) is in use")
    ///     .code("E_PORT_IN_USE")
    ///     .help("Stop the other program, or change the PORT.");
    ///
    /// eprintln!("{}", exception.prettify());
    /// ```
    pub fn prettify(&self) -> String {
        use crate::Color;

        let key = |name: &str| {
            Color::gray()
                .bold()
                .bg_hex("#f18b0e")
                .paint(format!(" {name} "))
        };
        let orange = |value: &Value| match value {
            Value::String(text) => Color::orange().paint(Color::apply(text)),
            other => Color::orange().paint(serde_json::to_string_pretty(other).unwrap_or_default()),
        };
        let title = match self.code.is_empty() {
            true => &self.name,
            false => &self.code,
        };
        let mut text = format!(
            "{}\n\n{}",
            Color::gray().bold().bg_red().paint(format!(" {title} ")),
            Color::apply(&self.message)
        );

        if !self.details.is_empty() {
            let details: Vec<String> = self.details.iter().map(orange).collect();

            text.push_str(&format!("\n\n{}\n\n{}", key("DETAILS"), details.join("\n")));
        }

        if let Some(other_infos) = self.other_infos.as_ref().filter(|value| !is_empty(value)) {
            text.push_str(&format!(
                "\n\n{}\n\n{}",
                key("OTHER INFOS"),
                orange(other_infos)
            ));
        }

        if let Some(help) = self.help.as_ref().filter(|help| !help.is_empty()) {
            text.push_str(&format!(
                "\n\n{}\n\n  {}",
                Color::gray().bold().bg_green().paint(" HELP "),
                Color::green().paint(Color::apply(help))
            ));
        }

        text.push_str(&format!("\n\n  {}", Color::cyan().paint("-----")));
        text.push_str(&format!(
            "\n\n  {}",
            Color::gray().paint(format!("at {}", self.location))
        ));

        for cause in self.causes() {
            text.push_str(&format!(
                "\n  {}",
                Color::gray().paint(format!("caused by: {cause}"))
            ));
        }

        text
    }
}

/// Whether a value has nothing to show: `null`, `""`, `[]` or `{}`.
fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        _ => false,
    }
}

impl<E: Error + Send + Sync + 'static> From<E> for Exception {
    #[track_caller]
    fn from(error: E) -> Self {
        Self::from_source(Box::new(error), short_name(type_name::<E>()))
    }
}

impl Exception {
    #[track_caller]
    fn from_source(source: Box<dyn Error + Send + Sync>, name: String) -> Self {
        let source: Source = match source.downcast::<StandardError>() {
            Ok(error) => return error.0,
            Err(source) => Arc::from(source),
        };
        let mut exception = Self::new(source.to_string());

        exception.name = name;

        if let Some(description) = describe(source.as_ref()) {
            exception.status = description.status;
            exception.code = description.code.to_string();
            exception.help = description.help;
            exception.other_infos = description.other_infos;
            exception.details = match description.details {
                Some(Value::Array(details)) => details,
                Some(detail) => vec![detail],
                None => Vec::new(),
            };
        }

        exception.source = Some(source);
        exception
    }
}

impl Deref for Exception {
    type Target = ExceptionData;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Exception {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Display for Exception {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

/// Written to be read by a person: it is what a failed test or `main` prints.
impl Debug for Exception {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} ({}): {}\n  at {}",
            self.code, self.status, self.message, self.location
        )?;

        for cause in self.causes() {
            write!(formatter, "\n  caused by: {cause}")?;
        }

        for detail in &self.details {
            write!(formatter, "\n  detail: {detail}")?;
        }

        if let Some(other_infos) = &self.other_infos {
            write!(formatter, "\n  other infos: {other_infos}")?;
        }

        if let Some(help) = &self.help {
            write!(formatter, "\n  help: {help}")?;
        }

        Ok(())
    }
}

struct StandardError(Exception);

impl Debug for StandardError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        Debug::fmt(&self.0, formatter)
    }
}

impl Display for StandardError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(&self.0, formatter)
    }
}

impl Error for StandardError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.0.first_cause()
    }
}

/// Add information to an error in the same line where it may happen.
///
/// It works with any `Result` whose error `?` converts, including the ones from other
/// libraries.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// fn read_age(text: &str) -> Result<u8> {
///     text.parse::<u8>().with_status(422).with_message("The age must be a number.")
/// }
///
/// assert_eq!(read_age("ten").unwrap_err().status, 422);
/// ```
pub trait WithException<T>: Sized {
    /// Turn the error into an [`Exception`], without changing anything else.
    ///
    /// # Errors
    ///
    /// Returns the error that was already there.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let result: Result<u8> = "ten".parse::<u8>().with_exception();
    ///
    /// assert!(result.is_err());
    /// ```
    fn with_exception(self) -> Result<T>;

    /// Choose the HTTP status of the error.
    ///
    /// # Errors
    ///
    /// Returns the error that was already there, with this status.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let result = "ten".parse::<u8>().with_status(422);
    ///
    /// assert_eq!(result.unwrap_err().status, 422);
    /// ```
    #[track_caller]
    fn with_status(self, status: u16) -> Result<T> {
        match self.with_exception() {
            Ok(value) => Ok(value),
            Err(exception) => Err(exception.status(status)),
        }
    }

    /// Choose the code that identifies the error.
    ///
    /// # Errors
    ///
    /// Returns the error that was already there, with this code.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let result = "ten".parse::<u8>().with_code("E_INVALID_AGE");
    ///
    /// assert_eq!(result.unwrap_err().code, "E_INVALID_AGE");
    /// ```
    #[track_caller]
    fn with_code(self, code: &str) -> Result<T> {
        match self.with_exception() {
            Ok(value) => Ok(value),
            Err(exception) => Err(exception.code(code)),
        }
    }

    /// Replace the message of the error. The original one is still in its causes.
    ///
    /// # Errors
    ///
    /// Returns the error that was already there, with this message.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let result = "ten".parse::<u8>().with_message("The age must be a number.");
    ///
    /// assert_eq!(result.unwrap_err().message, "The age must be a number.");
    /// ```
    #[track_caller]
    fn with_message(self, message: &str) -> Result<T> {
        match self.with_exception() {
            Ok(value) => Ok(value),
            Err(exception) => Err(exception.message(message)),
        }
    }

    /// Say how to solve the error.
    ///
    /// # Errors
    ///
    /// Returns the error that was already there, with this help text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let result = "ten".parse::<u8>().with_help("Use only digits.");
    ///
    /// assert_eq!(result.unwrap_err().help.as_deref(), Some("Use only digits."));
    /// ```
    #[track_caller]
    fn with_help(self, help: &str) -> Result<T> {
        match self.with_exception() {
            Ok(value) => Ok(value),
            Err(exception) => Err(exception.help(help)),
        }
    }
}

impl<T, E: Into<Exception>> WithException<T> for std::result::Result<T, E> {
    #[track_caller]
    fn with_exception(self) -> Result<T> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(error.into()),
        }
    }
}

/// What `#[derive(Exception)]` knows about one error.
#[doc(hidden)]
pub struct Description {
    pub status: u16,
    pub code: &'static str,
    pub help: Option<String>,
    pub details: Option<Value>,
    pub other_infos: Option<Value>,
}

/// Describe an error, when it has the type that this function knows.
#[doc(hidden)]
pub struct Describer(pub fn(&(dyn Error + 'static)) -> Option<Description>);

inventory::collect!(Describer);

/// Register the description of an error type while the program is compiled.
///
/// `Exception::from` receives any error, and this is how it finds the ones that used
/// `#[derive(Exception)]`.
#[doc(hidden)]
#[macro_export]
macro_rules! describe_error {
    ($common:path, $error:ty, $describe:path) => {
        $crate::__private::inventory::submit! {
            $crate::__private::Describer(|error| error.downcast_ref::<$error>().map($describe))
        }
    };
}

fn describe(error: &(dyn Error + 'static)) -> Option<Description> {
    inventory::iter::<Describer>
        .into_iter()
        .find_map(|describer| (describer.0)(error))
}

#[doc(hidden)]
pub fn to_value(value: &impl Serialize) -> Option<Value> {
    // `None` is no information, so it does not become `null` in the JSON.
    serde_json::to_value(value)
        .ok()
        .filter(|value| !value.is_null())
}

/// `app::errors::BookingError` becomes `BookingError`, and `reqwest::error::Error`
/// becomes `reqwest::Error`, because `Error` alone says nothing. The `Error` of the standard
/// library, as `std::io::Error`, stays `Error`.
fn short_name(path: &str) -> String {
    let path = path.split('<').next().unwrap_or(path);
    let name = path.rsplit("::").next().unwrap_or(path);

    match path.split("::").next() {
        Some("std" | "core" | "alloc") => name.to_string(),
        Some(library) if name == "Error" && library != name => format!("{library}::{name}"),
        _ => name.to_string(),
    }
}
