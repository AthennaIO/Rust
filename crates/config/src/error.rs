use std::cell::RefCell;
use std::fmt::{self, Display, Formatter};

use athenna_common::{Error, Exception};

/// What can go wrong in the configuration.
///
/// No message has a value of a variable or of a configuration, because it may be a
/// secret. They have only names and what was expected.
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum ConfigError {
    /// The environment has wrong or missing variables. It lists all of them.
    #[error("the environment is invalid:{0}")]
    #[exception(help = "Fix the variables in the `.env` file, or in the environment.")]
    Invalid(Problems),

    /// No configuration has this key.
    #[error("`{key}` is not a configuration: {hint}")]
    #[exception(help = "Check the name of the key. It uses the names of the fields.")]
    UnknownKey {
        /// The key that was used.
        key: String,
        /// What the section has, or why the key does not exist.
        hint: String,
    },

    /// The value does not have the type of the configuration.
    #[error("`{key}` expects {expected}")]
    WrongType {
        /// The key that was changed.
        key: String,
        /// What the configuration accepts.
        expected: String,
    },

    /// `push()` was used on a value that is not a list.
    #[error("`{key}` is not a list")]
    NotList {
        /// The key that was changed.
        key: String,
    },

    /// `delete()` was used on a value that the section requires.
    #[error("`{key}` cannot be deleted, because the section requires it")]
    #[exception(help = "Only a value with `Option` or an entry of a map can be deleted.")]
    Required {
        /// The key that was deleted.
        key: String,
    },

    /// A `.env` file exists, but could not be read.
    #[error("the file `{path}` could not be read: {reason}")]
    File {
        /// Where the file is.
        path: String,
        /// Why it failed, as the operating system says.
        reason: String,
    },
}

/// The problems of the environment, one per line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Problems(Vec<Problem>);

impl Problems {
    /// The problems, in the order they were found.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// # use athenna_config::{ConfigError, Problems};
    /// let error = ConfigError::Invalid(Problems::default());
    ///
    /// if let ConfigError::Invalid(problems) = error {
    ///     assert!(problems.list().is_empty());
    /// }
    /// ```
    pub fn list(&self) -> &[Problem] {
        &self.0
    }

    pub(crate) fn push(&mut self, problem: Problem) {
        if !self.0.contains(&problem) {
            self.0.push(problem);
        }
    }

    pub(crate) fn extend(&mut self, problems: Vec<Problem>) {
        for problem in problems {
            self.push(problem);
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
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

/// One problem of the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Problem {
    /// A variable with `required` is not set, or is empty.
    Missing {
        /// The name of the variable.
        name: String,
    },
    /// A variable has a value that does not convert to the type of its field.
    Invalid {
        /// The name of the variable.
        name: String,
        /// What it accepts, such as "`true` or `false`".
        expected: String,
    },
    /// Two sections use the same key.
    SameKey {
        /// The key.
        key: String,
    },
}

impl Display for Problem {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { name } => write!(formatter, "`{name}` is required, but is not set"),
            Self::Invalid { name, expected } => write!(formatter, "`{name}` must be {expected}"),
            Self::SameKey { key } => write!(formatter, "two sections use the key `{key}`"),
        }
    }
}

thread_local! {
    /// The problems of the sections that this thread is building now.
    static FOUND: RefCell<Option<Vec<Problem>>> = const { RefCell::new(None) };
}

/// Run `build` and keep the problems that it found.
pub(crate) fn collect<T>(build: impl FnOnce() -> T) -> (T, Vec<Problem>) {
    /// Puts back the list of the section that was being built before, if any.
    struct Restore(Option<Vec<Problem>>);

    impl Drop for Restore {
        fn drop(&mut self) {
            FOUND.with(|found| *found.borrow_mut() = self.0.take());
        }
    }

    let restore = Restore(FOUND.with(|found| found.borrow_mut().replace(Vec::new())));
    let value = build();
    let problems = FOUND
        .with(|found| found.borrow_mut().take())
        .unwrap_or_default();

    drop(restore);

    (value, problems)
}

/// Write down a problem, when a section is being built.
pub(crate) fn report(problem: Problem) {
    FOUND.with(|found| {
        if let Some(problems) = found.borrow_mut().as_mut() {
            problems.push(problem);
        }
    });
}
