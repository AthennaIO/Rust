//! Commands run in another process of the application, by `Artisan::call_in_child()`.

use std::ffi::OsString;
use std::fmt::{self, Debug, Formatter};
use std::future::{Future, IntoFuture};
use std::path::{Path, PathBuf};
use std::pin::Pin;

use athenna_common::{CommandOutput, Exec, Result};
use athenna_config::Env;

use crate::{ArtisanError, split};

/// [`Artisan::call_in_child()`](crate::Artisan::call_in_child), with its options. `.await`
/// runs it.
///
/// # Examples
///
/// ```no_run
/// use athenna_artisan::prelude::*;
/// use athenna_common::prelude::*;
///
/// # async fn run() -> Result<()> {
/// let output = Artisan::call_in_child("user:create").input("Ana\nyes\n").await?;
/// # Ok(())
/// # }
/// ```
#[derive(Clone, PartialEq, Eq)]
#[must_use = "it does nothing until `.await`"]
pub struct CallInChild {
    text: String,
    path: Option<PathBuf>,
    input: Option<Vec<u8>>,
}

/// The input stays out, as it may have a password.
impl Debug for CallInChild {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CallInChild")
            .field("text", &self.text)
            .field("path", &self.path)
            .field("input", &self.input.as_ref().map(|_| "***"))
            .finish()
    }
}

impl CallInChild {
    pub(crate) fn new(text: String) -> Self {
        Self {
            text,
            path: None,
            input: None,
        }
    }

    /// Run another binary, instead of the one of the application.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_artisan::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # async fn run() -> Result<()> {
    /// let output = Artisan::call_in_child("list").path("target/debug/worker").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn path(mut self, path: impl AsRef<Path>) -> Self {
        self.path = Some(path.as_ref().to_path_buf());
        self
    }

    /// What the command reads from its standard input: one line for each question of
    /// `self.prompt`. Without it, the input is empty, so each question takes its default.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_artisan::prelude::*;
    /// use athenna_common::prelude::*;
    ///
    /// # async fn run() -> Result<()> {
    /// let output = Artisan::call_in_child("user:create").input("Ana\nyes\n").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn input(mut self, input: impl Into<Vec<u8>>) -> Self {
        self.input = Some(input.into());
        self
    }
}

impl IntoFuture for CallInChild {
    type Output = Result<CommandOutput>;
    type IntoFuture = Pin<Box<dyn Future<Output = Result<CommandOutput>> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let arguments = split::split(&self.text)?;
            let path = match self.path {
                Some(path) => path,
                None => application()?.ok_or(ArtisanError::NoBinary)?,
            };
            // `Exec::command()` splits by the spaces, and `\ ` keeps one in the path.
            let program = path.display().to_string().replace(' ', "\\ ");
            let mut command = Exec::command(&program).reject(false);

            for argument in arguments {
                command = command.arg(argument);
            }

            // What Athenna read, as `APP_ENV=test` in a test, reaches the child too.
            for (name, value) in Env::variables() {
                command = command.env(name, value.expose().clone());
            }

            if let Some(input) = self.input {
                command = command.input(input);
            }

            Ok(command.await?)
        })
    }
}

/// The binary of the application. In a test of `tests/`, the one that Cargo built for it;
/// otherwise this same program. `None` in a test that Cargo gave no binary, as a test of
/// `src/`: the program is the one of the tests, which would read the command as a filter.
pub(crate) fn application() -> std::io::Result<Option<PathBuf>> {
    if let Some(path) = built() {
        return Ok(Some(path));
    }

    let program = std::env::current_exe()?;
    let under_cargo = std::env::var_os("CARGO_PKG_NAME").is_some();

    Ok((!under_cargo || !is_test(&program)).then_some(program))
}

/// Whether the program is a test that Cargo built: its name ends with `-` and 16 hex
/// digits, as `child-3969a7ef23516e1b`. The binaries of `cargo run` keep their names.
fn is_test(program: &Path) -> bool {
    let Some(stem) = program.file_stem().and_then(|stem| stem.to_str()) else {
        return false;
    };

    stem.rsplit_once('-').is_some_and(|(_, hash)| {
        hash.len() == 16
            && hash
                .chars()
                .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit))
    })
}

/// The binary that Cargo built for the tests of the package, from `CARGO_BIN_EXE_<name>`.
pub(crate) fn built() -> Option<PathBuf> {
    let package = std::env::var("CARGO_PKG_NAME").ok();

    binary_of(std::env::vars_os(), package.as_deref())
}

/// The binary named as the package, or else the only one.
fn binary_of(
    variables: impl IntoIterator<Item = (OsString, OsString)>,
    package: Option<&str>,
) -> Option<PathBuf> {
    let binaries: Vec<(String, PathBuf)> = variables
        .into_iter()
        .filter_map(|(name, value)| {
            let name = name.to_str()?.strip_prefix("CARGO_BIN_EXE_")?.to_string();

            Some((name, PathBuf::from(value)))
        })
        .collect();

    if let Some((_, path)) = binaries
        .iter()
        .find(|(name, _)| Some(name.as_str()) == package)
    {
        return Some(path.clone());
    }

    match binaries.as_slice() {
        [(_, path)] => Some(path.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variables(names: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        names
            .iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect()
    }

    #[test]
    fn the_binary_named_as_the_package_comes_first() {
        let found = binary_of(
            variables(&[
                ("CARGO_BIN_EXE_worker", "/target/debug/worker"),
                ("CARGO_BIN_EXE_acme", "/target/debug/acme"),
                ("PATH", "/bin"),
            ]),
            Some("acme"),
        );

        assert_eq!(found, Some(PathBuf::from("/target/debug/acme")));
    }

    #[test]
    fn the_only_binary_is_the_one() {
        let found = binary_of(
            variables(&[("CARGO_BIN_EXE_app", "/target/debug/app")]),
            Some("acme"),
        );

        assert_eq!(found, Some(PathBuf::from("/target/debug/app")));
    }

    #[test]
    fn a_test_of_cargo_is_known_by_its_name() {
        assert!(is_test(Path::new(
            "/target/debug/deps/child-3969a7ef23516e1b"
        )));
        assert!(is_test(Path::new(
            "C:/target/debug/deps/app-42b9ce73e8571bdb.exe"
        )));
        assert!(!is_test(Path::new("/target/debug/app")));
        assert!(!is_test(Path::new("/target/debug/my-app")));
        assert!(!is_test(Path::new("/usr/bin/acme-0123456789ABCDEF")));
    }

    #[test]
    fn this_test_has_no_binary_of_the_application() {
        assert_eq!(application().unwrap(), None);
    }

    #[test]
    fn two_binaries_without_the_package_give_none() {
        let two = variables(&[
            ("CARGO_BIN_EXE_api", "/target/debug/api"),
            ("CARGO_BIN_EXE_worker", "/target/debug/worker"),
        ]);

        assert_eq!(binary_of(two, Some("acme")), None);
        assert_eq!(binary_of(variables(&[("PATH", "/bin")]), None), None);
    }
}
