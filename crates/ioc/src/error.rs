use std::fmt::{self, Display, Formatter};

use athenna_common::{Error, Exception};

/// What can go wrong in the service container.
///
/// No message has a value of the configuration, because it may be a secret.
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum IocError {
    /// Some `#[value]` of the services cannot be read. It lists all of them.
    #[error("the services are invalid:{0}")]
    #[exception(help = "Fix the keys of `#[value]`, or the types of their fields.")]
    Invalid(Problems),
}

/// The problems that [`Ioc::check()`](crate::Ioc::check) found, each on its own line.
///
/// # Examples
///
/// ```
/// use athenna_ioc::{IocError, Problems};
///
/// let error = IocError::Invalid(Problems::default());
///
/// assert_eq!(error.to_string(), "the services are invalid:");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Problems(Vec<Problem>);

impl Problems {
    /// Each problem, in the order they were found.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::Problems;
    ///
    /// assert!(Problems::default().list().is_empty());
    /// ```
    pub fn list(&self) -> &[Problem] {
        &self.0
    }
}

impl From<Vec<Problem>> for Problems {
    fn from(problems: Vec<Problem>) -> Self {
        Self(problems)
    }
}

impl Display for Problems {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        for problem in &self.0 {
            write!(formatter, "\n  - {problem}")?;
        }

        Ok(())
    }
}

/// One `#[value]` that the configuration cannot fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The struct of the service, such as `Mailer`.
    pub service: String,
    /// The field, such as `from`.
    pub field: String,
    /// What is wrong, as the configuration says.
    pub reason: String,
}

impl Display for Problem {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "`{}.{}`: {}",
            self.service, self.field, self.reason
        )
    }
}

/// Used by the code of `#[service]`.
#[doc(hidden)]
pub fn problem(service: &str, field: &str, reason: String) -> Problem {
    Problem {
        service: service.to_string(),
        field: field.to_string(),
        reason,
    }
}
