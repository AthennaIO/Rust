use std::path::{Component, Path as StdPath, PathBuf};
use std::sync::{LazyLock, PoisonError, RwLock};

use serde::{Deserialize, Serialize};

/// The folders of the project, such as `Path::views("users/index.html")`.
///
/// Each folder is inside the folder where the program runs, and can be changed with its
/// `set_` method, as `Path::set_views("templates")`.
///
/// The paths are joined and cleaned without touching the disk: `a/../b` is `b`, and a
/// `/` at the start of `sub` is ignored, so the result stays inside the folder. Never
/// build a path with a text that came from a user: `..` can still leave the folder.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// assert_eq!(Path::views("users/index.html"), Path::pwd("resources/views/users/index.html"));
/// assert_eq!(Path::storage("logs/../app.log"), Path::pwd("src/storage/app.log"));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Path;

static DIRS: LazyLock<RwLock<PathDirs>> = LazyLock::new(|| RwLock::new(PathDirs::default()));

macro_rules! dirs {
    ($($field:ident, $setter:ident, $json:literal, $default:literal, $what:literal;)*) => {
        /// Where each folder of the project is, from the folder where the program runs.
        ///
        /// In JSON, the keys are the ones of `directories` in the section `rc` of the
        /// configuration, as they were in `.athennarc.json`, such as `api_resources`.
        ///
        /// # Examples
        ///
        /// ```
        /// use athenna_common::prelude::*;
        ///
        /// assert_eq!(PathDirs::default().views, "resources/views");
        /// ```
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct PathDirs {
            $(
                #[doc = concat!("The folder of ", $what, ". `", $default, "` by default.")]
                #[serde(rename = $json)]
                pub $field: String,
            )*
        }

        impl Default for PathDirs {
            fn default() -> Self {
                Self { $($field: $default.to_string(),)* }
            }
        }

        impl Path {
            $(
                #[doc = concat!("The folder of ", $what, ", with `sub` inside it. Use `\"\"` for the folder itself.")]
                ///
                /// # Examples
                ///
                /// ```
                /// # use athenna_common::prelude::*;
                #[doc = concat!("assert_eq!(Path::", stringify!($field), "(\"a.txt\"), Path::pwd(\"", $default, "/a.txt\"));")]
                /// ```
                pub fn $field(sub: impl AsRef<StdPath>) -> PathBuf {
                    let folder = read().$field.clone();

                    Self::inside(&folder, sub.as_ref())
                }

                #[doc = concat!("Change the folder of ", $what, " for the whole program.")]
                ///
                /// A relative folder starts where the program runs.
                ///
                /// # Examples
                ///
                /// ```no_run
                /// # use athenna_common::prelude::*;
                #[doc = concat!("Path::", stringify!($setter), "(\"other/folder\");")]
                /// ```
                pub fn $setter(folder: impl Into<String>) {
                    let folder = folder.into();

                    DIRS.write().unwrap_or_else(PoisonError::into_inner).$field = folder;
                }
            )*
        }
    };
}

dirs! {
    bin, set_bin, "bin", "bin", "the programs";
    src, set_src, "src", "src", "the source code";
    app, set_app, "app", "app", "the application";
    bootstrap, set_bootstrap, "bootstrap", "bootstrap", "what starts the application";
    config, set_config, "config", "src/config", "the configuration files";
    database, set_database, "database", "src/database", "the database";
    lang, set_lang, "lang", "src/lang", "the translations of the code";
    events, set_events, "events", "src/events", "the events";
    listeners, set_listeners, "listeners", "src/events/listeners", "the listeners of events";
    providers, set_providers, "providers", "src/providers", "the providers";
    facades, set_facades, "facades", "src/facades", "the facades";
    public, set_public, "public", "public", "the public files";
    resources, set_resources, "resources", "resources", "the resources, such as views";
    api_resources, set_api_resources, "api_resources", "src/resources", "the API resources";
    routes, set_routes, "routes", "src/routes", "the routes";
    storage, set_storage, "storage", "src/storage", "the files the application saves";
    tests, set_tests, "tests", "tests", "the tests";
    logs, set_logs, "logs", "src/storage/logs", "the logs";
    views, set_views, "views", "resources/views", "the views";
    static_files, set_static_files, "static", "public/static", "the static files";
    assets, set_assets, "assets", "public/assets", "the assets";
    locales, set_locales, "locales", "resources/locales", "the translations of the views";
    stubs, set_stubs, "stubs", "tests/stubs", "the stubs of the tests";
    fixtures, set_fixtures, "fixtures", "tests/fixtures", "the fixtures of the tests";
    mcp, set_mcp, "mcp", "src/mcp", "the MCP server";
    http, set_http, "http", "src/http", "the HTTP server";
    guards, set_guards, "guards", "src/http/guards", "the guards";
    console, set_console, "console", "src/console", "the console";
    models, set_models, "models", "src/models", "the models";
    services, set_services, "services", "src/services", "the services";
    jobs, set_jobs, "jobs", "src/jobs", "the jobs";
    workers, set_workers, "workers", "src/workers", "the workers";
    repositories, set_repositories, "repositories", "src/repositories", "the repositories";
    commands, set_commands, "commands", "src/console/commands", "the commands";
    controllers, set_controllers, "controllers", "src/http/controllers", "the controllers";
    tools, set_tools, "tools", "src/mcp/tools", "the tools of the MCP server";
    exceptions, set_exceptions, "exceptions", "src/exceptions", "the exceptions";
    middlewares, set_middlewares, "middlewares", "src/http/middlewares", "the middlewares";
    interceptors, set_interceptors, "interceptors", "src/http/interceptors", "the interceptors";
    terminators, set_terminators, "terminators", "src/http/terminators", "the terminators";
    validators, set_validators, "validators", "src/validators", "the validators";
    cron, set_cron, "cron", "src/cron", "the scheduled tasks";
    schedulers, set_schedulers, "schedulers", "src/cron/schedulers", "the schedulers";
    migrations, set_migrations, "migrations", "src/database/migrations", "the migrations";
    seeders, set_seeders, "seeders", "src/database/seeders", "the seeders";
}

impl Path {
    /// The folder where the program runs, with `sub` inside it.
    ///
    /// When the system cannot tell the folder, because it was removed, it is `.`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Path::pwd(""), std::env::current_dir().unwrap());
    /// assert_eq!(Path::pwd("/a/b/../c/"), std::env::current_dir().unwrap().join("a/c"));
    /// ```
    pub fn pwd(sub: impl AsRef<StdPath>) -> PathBuf {
        let pwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

        join(&pwd, sub.as_ref())
    }

    /// The temporary folder of the system, with `sub` inside it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Path::vm_tmp("a.txt"), std::env::temp_dir().join("a.txt"));
    /// ```
    pub fn vm_tmp(sub: impl AsRef<StdPath>) -> PathBuf {
        join(&std::env::temp_dir(), sub.as_ref())
    }

    /// The home folder of the user that runs the program, with `sub` inside it. It is the
    /// temporary folder when the system has no home.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Path::vm_home(".ssh").ends_with(".ssh"));
    /// ```
    pub fn vm_home(sub: impl AsRef<StdPath>) -> PathBuf {
        let home = std::env::home_dir().unwrap_or_else(std::env::temp_dir);

        join(&home, sub.as_ref())
    }

    /// A path without the extension of its file.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Path::remove_ext("src/models/user.rs"), std::path::PathBuf::from("src/models/user"));
    /// assert_eq!(Path::remove_ext("user"), std::path::PathBuf::from("user"));
    /// ```
    pub fn remove_ext(path: impl AsRef<StdPath>) -> PathBuf {
        path.as_ref().with_extension("")
    }

    /// A copy of where each folder is now.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Path::dirs().storage, "src/storage");
    /// ```
    pub fn dirs() -> PathDirs {
        read().clone()
    }

    /// Change some folders at once, for the whole program. Call it when the application
    /// starts, because two calls at the same time may lose one of the changes.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// Path::merge_dirs(|dirs| {
    ///     dirs.views = "templates".to_string();
    ///     dirs.public = "static".to_string();
    /// });
    /// ```
    pub fn merge_dirs(change: impl FnOnce(&mut PathDirs)) {
        // The function runs without the lock, so it can call `Path` itself.
        let mut dirs = Self::dirs();

        change(&mut dirs);
        *DIRS.write().unwrap_or_else(PoisonError::into_inner) = dirs;
    }

    /// `sub` inside a folder of the project.
    fn inside(folder: &str, sub: &StdPath) -> PathBuf {
        let folder = StdPath::new(folder);

        match folder.is_absolute() {
            true => join(folder, sub),
            false => join(&Self::pwd(folder), sub),
        }
    }
}

fn read() -> std::sync::RwLockReadGuard<'static, PathDirs> {
    DIRS.read().unwrap_or_else(PoisonError::into_inner)
}

/// `sub` inside `base`, cleaned: `.` and `..` are solved without
/// touching the disk, and a `/` at the start of `sub` does not leave `base`.
pub(crate) fn join(base: &StdPath, sub: &StdPath) -> PathBuf {
    let mut path = normalize(base);

    for component in sub.components() {
        match component {
            Component::Normal(part) => path.push(part),
            Component::ParentDir => {
                path.pop();
            }
            Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
        }
    }

    path
}

/// A path with `.` and `..` solved, without touching the disk.
pub(crate) fn normalize(path: &StdPath) -> PathBuf {
    let mut normalized = PathBuf::new();

    for component in path.components() {
        match component {
            Component::ParentDir => {
                if !normalized.pop() && !normalized.has_root() {
                    normalized.push("..");
                }
            }
            Component::CurDir => {}
            other => normalized.push(other),
        }
    }

    normalized
}
