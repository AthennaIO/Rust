//! What the application reads before its providers: the folder, `.env`, the configuration
//! and the routes.

use std::path::Path as StdPath;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use athenna_common::{Exception, Path, PathDirs, Result};
use athenna_config::{Config, Env, Rc};
use athenna_ioc::{Application, Ioc};

use crate::routes;

/// The name and the version of the package of the program, from its `Cargo.toml`.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct Package {
    /// `CARGO_PKG_NAME`.
    pub name: &'static str,
    /// `CARGO_PKG_VERSION`.
    pub version: &'static str,
    /// The `env_path` of `#[athenna::main]`: the `.env` file to read instead of the one of
    /// `APP_ENV`.
    pub env_path: Option<&'static str>,
}

/// The process was prepared.
static PREPARED: Mutex<bool> = Mutex::new(false);

/// The configuration and the services were checked.
static CHECKED: AtomicBool = AtomicBool::new(false);

/// Prepare the process once: the folder of the project, the console routes, the
/// `APP_ENV` of the command, `.env` and the variables of the application. With `export`,
/// the variables of `.env` also go to the process.
///
/// `export` is only for `#[athenna::main]`, before the runtime starts, while the program
/// has a single thread.
pub(crate) fn prepare(package: Option<Package>, export: bool) -> Result<()> {
    let mut prepared = PREPARED.lock().unwrap_or_else(PoisonError::into_inner);

    if *prepared {
        return Ok(());
    }

    base_path()?;
    routes::register_console();

    // A test already read `.env.test`, and reading again would forget its `Config::set()`.
    if !Env::is_loaded() {
        read_env(package)?;
    }

    if export {
        export_variables();
    }

    *prepared = true;

    Ok(())
}

/// Check the configuration and the services, give the folders to `Path`, keep the
/// applications in `rc.environments` and register the routes of HTTP.
pub(crate) fn load(applications: &[Application]) -> Result<()> {
    // Once in the process: `Config::load()` builds the sections again from the
    // environment, which would forget what a test or a provider changed with
    // `Config::set()` after the first boot.
    if !CHECKED.load(Ordering::SeqCst) {
        Config::load()?;
        Ioc::check()?;
        CHECKED.store(true, Ordering::SeqCst);
    }

    directories()?;
    Config::set(
        "rc.environments",
        applications
            .iter()
            .map(|application| name(*application))
            .collect::<Vec<_>>(),
    )?;
    routes::register_http();

    Ok(())
}

/// The name of an application, as `rc.environments` keeps it.
pub(crate) fn name(application: Application) -> &'static str {
    match application {
        Application::Http => "http",
        Application::Console => "console",
        Application::Cron => "cron",
        Application::Worker => "worker",
        _ => "unknown",
    }
}

/// `APP_BASE_PATH`, from the environment of the process, becomes the current folder, so
/// every relative path of the project starts there.
fn base_path() -> Result<()> {
    let Some(folder) = std::env::var_os("APP_BASE_PATH").filter(|folder| !folder.is_empty()) else {
        return Ok(());
    };

    std::env::set_current_dir(&folder).map_err(|error| {
        Exception::new(format!(
            "The folder of `APP_BASE_PATH`, {}, cannot be used: {error}.",
            StdPath::new(&folder).display()
        ))
        .code("E_BASE_PATH")
        .help("Set `APP_BASE_PATH` to the folder of the project, or remove it.")
    })
}

/// `APP_ENV` from `--env`, or from the setting `env` of the command, then `.env`, or the
/// file of `env_path`.
fn read_env(package: Option<Package>) -> Result<()> {
    choose_env();

    match package.and_then(|package| package.env_path) {
        Some(path) => read_env_path(StdPath::new(path))?,
        None => {
            Env::load()?;
        }
    }

    app_variables(package);

    Ok(())
}

/// The `.env` file of `env_path`, instead of the one of `APP_ENV`. A relative path starts at
/// the folder of the project.
fn read_env_path(path: &StdPath) -> Result<()> {
    let path = match path.is_absolute() {
        true => path.to_path_buf(),
        false => Path::pwd(path),
    };

    if !path.is_file() {
        return Err(Exception::new(format!(
            "The `.env` file {} does not exist.",
            path.display()
        ))
        .code("E_ENV_FILE")
        .help("Check the `env_path` of `#[athenna::main]`."));
    }

    Env::load_path(&path)?;

    Ok(())
}

/// The `APP_ENV` that the command of the arguments asks for, before `.env` is read.
fn choose_env() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();

    if let Some(environment) = athenna_artisan::__private::wanted_env(&arguments) {
        Env::set("APP_ENV", environment);
    }
}

/// `APP_NAME` and `APP_VERSION` from `Cargo.toml` when nothing gave them, and
/// `ATHENNA_VERSION`.
fn app_variables(package: Option<Package>) {
    if let Some(package) = package {
        if athenna_config::env::<String, _>("APP_NAME", String::new()).is_empty() {
            Env::set("APP_NAME", package.name);
        }

        if athenna_config::env::<String, _>("APP_VERSION", String::new()).is_empty() {
            Env::set("APP_VERSION", package.version);
        }
    }

    Env::set(
        "ATHENNA_VERSION",
        format!("Athenna Framework v{}", env!("CARGO_PKG_VERSION")),
    );
}

/// Give the variables that Athenna read to the process, without replacing the ones it
/// already has.
#[allow(unsafe_code)]
fn export_variables() {
    for (name, value) in Env::variables() {
        if std::env::var_os(&name).is_some() || name.is_empty() || name.contains(['=', '\0']) {
            continue;
        }

        let value = value.expose();

        if value.contains('\0') {
            continue;
        }

        // SAFETY: `#[athenna::main]` calls it first thing, before the runtime starts, so
        // the program has a single thread and nothing reads the environment at the same time.
        unsafe { std::env::set_var(&name, value) };
    }
}

/// The folders of `rc.directories` go to `Path`, by the names of `Path::dirs()`, as `api_resources`.
fn directories() -> Result<()> {
    let directories = Config::get::<Rc>().directories.clone();

    if directories.is_empty() {
        return Ok(());
    }

    let mut dirs = serde_json::to_value(Path::dirs())?;

    for (name, folder) in directories {
        if dirs.get(&name).is_none() {
            return Err(Exception::new(format!(
                "`rc.directories` has a folder `{name}` that `Path` does not know."
            ))
            .code("E_RC_DIRECTORY")
            .help("Use the names of `Path::dirs()`, as `views` or `storage`."));
        }

        dirs[name] = folder.into();
    }

    let dirs: PathDirs = serde_json::from_value(dirs)?;

    Path::merge_dirs(|current| *current = dirs);

    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn package(env_path: &str) -> Package {
        Package {
            name: "orders",
            version: "1.0.0",
            env_path: Some(env_path.to_string().leak()),
        }
    }

    #[test]
    fn the_file_of_env_path_is_read_and_given_to_the_process() {
        let folder = Path::vm_tmp(format!("athenna-core-env-path-{}", std::process::id()));
        let file = folder.join(".env.custom");

        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&file, "CUSTOM_GREETING=Hello\n").unwrap();

        prepare(Some(package(file.to_str().unwrap())), true).unwrap();

        assert_eq!(
            athenna_config::env::<String, _>("CUSTOM_GREETING", String::new()),
            "Hello"
        );
        assert_eq!(std::env::var("CUSTOM_GREETING").unwrap(), "Hello");
        assert_eq!(Env::file(), file);

        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_of_env_path_that_does_not_exist_stops_the_program() {
        let error = prepare(Some(package("missing/.env.custom")), false).unwrap_err();

        assert_eq!(error.code, "E_ENV_FILE");
        assert!(error.message.contains(".env.custom"), "{}", error.message);
    }
}
