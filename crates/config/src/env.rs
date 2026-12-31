use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path as StdPath, PathBuf};
use std::sync::{PoisonError, RwLock};

use athenna_common::{Path, Secret};
use serde::de::DeserializeOwned;

use crate::error::{Problem, report};
use crate::text::{self, Options};
use crate::{Config, ConfigError, Environment, dotenv};

/// The variables that Athenna read from `.env` files, or that a test set. They come
/// before the ones of the process, so a test never needs `unsafe`.
static VARIABLES: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

/// The file that `Env::load()` chose, until `Env::clear()`.
static LOADED: RwLock<Option<PathBuf>> = RwLock::new(None);

/// How deep `${NAME}` may go inside other variables, so one that names itself stops.
const MAX_DEPTH: usize = 16;

/// Read a variable of the environment, with the type of the default value.
///
/// An empty or missing variable gives the default. `${NAME}` inside a value is
/// replaced by the variable `NAME`. A value that does not convert to the type also
/// gives the default, and the boot lists it as a problem.
///
/// It is meant for a function with `#[config]`. A struct with `#[section]` uses
/// `#[env("NAME")]` in its fields instead.
///
/// # Examples
///
/// ```
/// # use athenna_config::prelude::*;
/// let port: u16 = env("DOCS_PORT", 3000);
/// let name: String = env("DOCS_NAME", "Athenna");
/// let dsn: Option<String> = env("DOCS_SENTRY_DSN", None);
///
/// assert_eq!(port, 3000);
/// assert_eq!(name, "Athenna");
/// assert_eq!(dsn, None);
/// ```
pub fn env<T: DeserializeOwned, D: DefaultFor<T>>(name: &str, default: D) -> T {
    match read(name, &Options::DEFAULT) {
        Some(Ok(value)) => value,
        Some(Err(())) | None => default.into_default(),
    }
}

/// Read and convert a variable. `None` when it is missing, and `Some(Err)` when it does
/// not convert, after the problem is written down.
fn read<T: DeserializeOwned>(name: &str, options: &Options) -> Option<Result<T, ()>> {
    let text = lookup(name)?;

    Some(text::parse(&text, options).map_err(|mismatch| {
        report(Problem::Invalid {
            name: name.to_string(),
            expected: mismatch.0,
        });
    }))
}

/// The value of a variable, with `${NAME}` replaced. `None` when missing or empty.
pub(crate) fn lookup(name: &str) -> Option<String> {
    let value = substitute(&raw(name)?, 0);

    (!value.is_empty()).then_some(value)
}

/// The value as it was written, from Athenna first and then from the process.
fn raw(name: &str) -> Option<String> {
    let variables = VARIABLES.read().unwrap_or_else(PoisonError::into_inner);

    variables
        .get(name)
        .cloned()
        .or_else(|| std::env::var(name).ok())
}

fn exists(name: &str) -> bool {
    let variables = VARIABLES.read().unwrap_or_else(PoisonError::into_inner);

    variables.contains_key(name) || std::env::var_os(name).is_some()
}

/// Replace each `${NAME}` by the variable `NAME`, or by nothing when it is missing.
fn substitute(text: &str, depth: usize) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(start) = rest.find("${") {
        let after = &rest[start + 2..];

        match after.find('}') {
            Some(end) if end > 0 => {
                // `!`, `$`, `{` and `}` are not part of the name.
                let name: String = after[..end]
                    .chars()
                    .filter(|letter| !matches!(letter, '!' | '$' | '{' | '}'))
                    .collect();

                result.push_str(&rest[..start]);

                if depth < MAX_DEPTH
                    && let Some(value) = raw(&name)
                {
                    result.push_str(&substitute(&value, depth + 1));
                }

                rest = &after[end + 1..];
            }
            _ => {
                result.push_str(&rest[..start + 2]);
                rest = after;
            }
        }
    }

    result.push_str(rest);
    result
}

/// The variables of the environment that Athenna reads.
///
/// [`Env::load()`] reads the `.env` file of the environment. A variable that the process
/// already has is kept, unless `OVERRIDE_ENV` is `true`. To read a variable, use [`env()`]
/// or `#[env("NAME")]`.
pub struct Env;

impl Env {
    /// Read the `.env` file of the environment, from the folder of the project.
    ///
    /// The environment is the `--env` flag, then the variable `APP_ENV`, then the
    /// `APP_ENV` written in `.env`. With one, the file is `.env.<environment>`, as
    /// `.env.test`. Without, it is `.env`. The `APP_ENV` of `.env` only counts when its
    /// file exists.
    ///
    /// It returns the file that was read, or `None` when it does not exist. Reading
    /// clears the configuration, so the sections read the new values.
    ///
    /// # Errors
    ///
    /// Fails when the file exists but cannot be read.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_config::prelude::*;
    /// # fn main() -> Result<(), ConfigError> {
    /// let file = Env::load()?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn load() -> Result<Option<PathBuf>, ConfigError> {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        let (path, environment) = resolve(&arguments, &raw, &Path::pwd(""));

        if let Some(environment) = environment {
            remember([("APP_ENV".to_string(), environment)], true);
        }

        let read = Self::load_file(&path)?;

        *LOADED.write().unwrap_or_else(PoisonError::into_inner) = Some(path.clone());

        Ok(read.then_some(path))
    }

    /// The `.env` file of the environment, whether it exists or not: `.env.<environment>`
    /// with an environment, as `.env.test`, and `.env` without one. After [`Env::load()`],
    /// the file that it chose, until [`Env::clear()`] or a new `APP_ENV` of [`Env::set()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// let file = Env::file();
    ///
    /// assert!(file.file_name().unwrap().to_string_lossy().starts_with(".env"));
    /// ```
    pub fn file() -> PathBuf {
        if let Some(path) = LOADED
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            return path;
        }

        let arguments: Vec<String> = std::env::args().skip(1).collect();

        resolve(&arguments, &raw, &Path::pwd("")).0
    }

    /// Read one `.env` file, wherever it is. It returns `false` when the file does not
    /// exist.
    ///
    /// # Errors
    ///
    /// Fails when the file exists but cannot be read.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// # fn main() -> Result<(), ConfigError> {
    /// assert!(!Env::load_file("missing/.env.docs")?);
    /// # Ok(())
    /// # }
    /// ```
    pub fn load_file(path: impl AsRef<StdPath>) -> Result<bool, ConfigError> {
        let path = path.as_ref();
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => {
                return Err(ConfigError::File {
                    path: path.display().to_string(),
                    reason: error.kind().to_string(),
                });
            }
        };
        let force = raw("OVERRIDE_ENV").is_some_and(|value| value == "true" || value == "(true)");

        remember(dotenv::parse(&text), force);

        Ok(true)
    }

    /// Set a variable for Athenna, in tests. The process keeps its own, so nothing
    /// changes for other libraries. It clears the configuration.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// Env::set("DOCS_SET_PORT", "4000");
    ///
    /// assert_eq!(env::<u16, _>("DOCS_SET_PORT", 3000), 4000);
    /// ```
    pub fn set(name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();

        // A new environment has another file.
        if name == "APP_ENV" {
            *LOADED.write().unwrap_or_else(PoisonError::into_inner) = None;
        }

        remember([(name, value.into())], true);
    }

    /// Forget every variable that Athenna read or that a test set, and the file that
    /// [`Env::load()`] chose. The ones of the process stay. It clears the configuration.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// Env::set("DOCS_FORGET_PORT", "4000");
    /// Env::clear();
    ///
    /// assert_eq!(env::<u16, _>("DOCS_FORGET_PORT", 3000), 3000);
    /// ```
    pub fn clear() {
        VARIABLES
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        *LOADED.write().unwrap_or_else(PoisonError::into_inner) = None;
        Config::clear();
    }

    /// Read this `.env` file instead of the one of the environment, as the `env_path` of
    /// `#[athenna::main]` asks. [`Env::file()`] gives it after, so `key:generate` writes the
    /// key there. It returns `false` when the file does not exist.
    ///
    /// # Errors
    ///
    /// Fails when the file exists but cannot be read.
    #[doc(hidden)]
    pub fn load_path(path: impl AsRef<StdPath>) -> Result<bool, ConfigError> {
        let path = path.as_ref().to_path_buf();
        let read = Self::load_file(&path)?;

        *LOADED.write().unwrap_or_else(PoisonError::into_inner) = Some(path);

        Ok(read)
    }

    /// Tell if [`Env::load()`] already read the `.env` of the environment, as the runner of
    /// the tests does, so the boot of `core` does not read it again.
    #[doc(hidden)]
    pub fn is_loaded() -> bool {
        LOADED
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// The variables that Athenna read or that a test set, to give them to the
    /// process. Only the boot of the application and `Artisan::call_in_child()` use it.
    #[doc(hidden)]
    pub fn variables() -> Vec<(String, Secret<String>)> {
        VARIABLES
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(name, value)| (name.clone(), Secret::new(value.clone())))
            .collect()
    }
}

/// Keep the variables. Without `force`, a variable that already exists stays.
fn remember(variables: impl IntoIterator<Item = (String, String)>, force: bool) {
    let new: Vec<_> = variables
        .into_iter()
        .filter(|(name, _)| force || !exists(name))
        .collect();

    VARIABLES
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .extend(new);
    Config::clear();
}

/// Find the `.env` file, and the `APP_ENV` that was read from `.env`, if any.
fn resolve(
    arguments: &[String],
    variable: &dyn Fn(&str) -> Option<String>,
    folder: &StdPath,
) -> (PathBuf, Option<String>) {
    let given = flag(arguments).or_else(|| variable("APP_ENV").filter(|value| !value.is_empty()));

    if let Some(environment) = given {
        return (folder.join(format!(".env.{environment}")), None);
    }

    let written = std::fs::read_to_string(folder.join(".env"))
        .ok()
        .and_then(|text| dotenv::parse(&text).shift_remove("APP_ENV"))
        .filter(|value| !value.is_empty() && folder.join(format!(".env.{value}")).is_file());

    match written {
        Some(environment) => (
            folder.join(format!(".env.{environment}")),
            Some(environment),
        ),
        None => (folder.join(".env"), None),
    }
}

/// The value of `--env value` or `--env=value`.
fn flag(arguments: &[String]) -> Option<String> {
    let mut arguments = arguments.iter().take_while(|argument| *argument != "--");

    while let Some(argument) = arguments.next() {
        if let Some(value) = argument.strip_prefix("--env=") {
            return Some(value.to_string()).filter(|value| !value.is_empty());
        }

        if argument == "--env" {
            return arguments
                .next()
                .filter(|value| !value.starts_with('-'))
                .cloned();
        }
    }

    None
}

/// Converts a default value to the type of a variable: `"text"` to a `String`, `3000`
/// to a `u16`, `None` to an `Option`.
///
/// A text default also has its `${NAME}` replaced.
///
/// # Examples
///
/// ```
/// # use athenna_config::prelude::*;
/// let name: String = DefaultFor::into_default("Athenna");
/// let port: Option<u16> = DefaultFor::into_default(3000);
///
/// assert_eq!(name, "Athenna");
/// assert_eq!(port, Some(3000));
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be the default of a `{T}`",
    note = "write a value of the type of the field"
)]
pub trait DefaultFor<T> {
    /// Convert the default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// let hosts: Vec<String> = DefaultFor::into_default(["a", "b"]);
    ///
    /// assert_eq!(hosts, ["a", "b"]);
    /// ```
    fn into_default(self) -> T;
}

impl<T> DefaultFor<T> for T {
    fn into_default(self) -> T {
        self
    }
}

impl<T> DefaultFor<Option<T>> for T {
    fn into_default(self) -> Option<T> {
        Some(self)
    }
}

impl DefaultFor<String> for &str {
    fn into_default(self) -> String {
        substitute(self, 0)
    }
}

impl DefaultFor<Option<String>> for &str {
    fn into_default(self) -> Option<String> {
        Some(substitute(self, 0))
    }
}

impl DefaultFor<Secret<String>> for &str {
    fn into_default(self) -> Secret<String> {
        Secret::new(substitute(self, 0))
    }
}

impl DefaultFor<Environment> for &str {
    fn into_default(self) -> Environment {
        Environment::from(self)
    }
}

impl DefaultFor<PathBuf> for &str {
    fn into_default(self) -> PathBuf {
        PathBuf::from(substitute(self, 0))
    }
}

impl<const N: usize> DefaultFor<Vec<String>> for [&str; N] {
    fn into_default(self) -> Vec<String> {
        self.into_iter().map(|text| substitute(text, 0)).collect()
    }
}

impl<T, const N: usize> DefaultFor<Vec<T>> for [T; N] {
    fn into_default(self) -> Vec<T> {
        self.into()
    }
}

/// The value of a field when its variable is missing: the default of its type.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no default, so its variable needs one",
    note = "write `default = ...` in `#[env]`, use `Option`, or implement `Default` for the type"
)]
pub trait Fallback {
    /// The default of the type.
    #[doc(hidden)]
    fn fallback() -> Self;
}

impl<T: Default> Fallback for T {
    fn fallback() -> Self {
        T::default()
    }
}

/// What the macro `#[section]` writes for each field.
pub(crate) mod field {
    use serde::de::DeserializeOwned;

    use super::{Fallback, read};
    use crate::error::{Problem, report};
    use crate::text::Options;

    /// `#[env("NAME", default = ...)]`.
    #[doc(hidden)]
    pub fn with_default<T: DeserializeOwned>(
        name: &str,
        options: &Options,
        default: impl FnOnce() -> T,
    ) -> T {
        match read(name, options) {
            Some(Ok(value)) => value,
            Some(Err(())) | None => default(),
        }
    }

    /// `#[env("NAME", required)]`.
    #[doc(hidden)]
    pub fn required<T: DeserializeOwned + Fallback>(name: &str, options: &Options) -> T {
        match read(name, options) {
            Some(Ok(value)) => value,
            Some(Err(())) => T::fallback(),
            None => {
                report(Problem::Missing {
                    name: name.to_string(),
                });

                T::fallback()
            }
        }
    }

    /// `#[env("NAME")]`.
    #[doc(hidden)]
    pub fn or_fallback<T: DeserializeOwned + Fallback>(name: &str, options: &Options) -> T {
        match read(name, options) {
            Some(Ok(value)) => value,
            Some(Err(())) | None => T::fallback(),
        }
    }

    /// `#[default]`.
    #[doc(hidden)]
    pub fn fallback<T: Fallback>() -> T {
        T::fallback()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{flag, resolve, substitute};

    fn arguments(list: &[&str]) -> Vec<String> {
        list.iter().map(|argument| argument.to_string()).collect()
    }

    #[test]
    fn reads_the_env_flag() {
        assert_eq!(
            flag(&arguments(&["serve", "--env", "test"])),
            Some("test".into())
        );
        assert_eq!(flag(&arguments(&["--env=local"])), Some("local".into()));
        assert_eq!(flag(&arguments(&["--env", "--watch"])), None);
        assert_eq!(flag(&arguments(&["--", "--env", "test"])), None);
        assert_eq!(flag(&arguments(&["serve"])), None);
    }

    #[test]
    fn the_flag_comes_before_app_env() {
        let folder = Path::new("/project");
        let app_env = |name: &str| (name == "APP_ENV").then(|| "local".to_string());

        assert_eq!(
            resolve(&arguments(&["--env", "test"]), &app_env, folder),
            (folder.join(".env.test"), None)
        );
        assert_eq!(
            resolve(&[], &app_env, folder),
            (folder.join(".env.local"), None)
        );
        assert_eq!(resolve(&[], &|_| None, folder), (folder.join(".env"), None));
    }

    #[test]
    fn a_dollar_without_braces_stays() {
        assert_eq!(substitute("pa$word ${} $${", 0), "pa$word ${} $${");
    }
}
