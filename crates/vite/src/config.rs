use std::collections::BTreeMap;
use std::path::{Path as StdPath, PathBuf};
use std::time::Duration;

use athenna_common::Path;
use athenna_config::{FromEnv, section};
use serde_json::Value;

/// The configuration of Vite, in the section `vite`.
///
/// The default values are the ones of the plugin `@athenna/vite/plugins/client`, so most
/// applications have no `#[config]` function for it. A relative path is inside the folder
/// where the application runs.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_config::prelude::*;
/// use athenna_vite::prelude::*;
///
/// #[config]
/// fn vite() -> ViteConfig {
///     ViteConfig {
///         assets_url: "https://cdn.example.com/assets".into(),
///         script_attributes: ViteConfig::attributes([("defer", true)]),
///         ..ViteConfig::default()
///     }
/// }
///
/// assert_eq!(Config::get::<ViteConfig>().script_attributes["defer"], true);
/// ```
#[section("vite")]
#[derive(Debug, Clone)]
pub struct ViteConfig {
    /// Write the tags. Off, `@vite()` and `@viteReactRefresh()` write nothing and `asset()`
    /// gives the path inside `assets_url`, and [`React`](crate::React) renders an empty text, so
    /// a test renders a page without a build.
    #[default(true)]
    pub enabled: bool,

    /// Where the URL of the files starts, as `/public/assets` or the one of a CDN.
    #[default("/public/assets".to_string())]
    pub assets_url: String,

    /// The folder where `npx vite build` writes the files.
    #[default("public/assets".to_string())]
    pub build_directory: String,

    /// The manifest of the build. Without it, `.vite/manifest.json` of `build_directory`.
    #[default]
    pub manifest_file: Option<String>,

    /// The file with the URL of the Vite server, which the plugin writes while it runs.
    #[default("public/hot".to_string())]
    pub hot_file: String,

    /// The attributes of each `<script>`, by name. `true` writes only the name, and `false`
    /// or `null` nothing.
    #[default]
    pub script_attributes: BTreeMap<String, Value>,

    /// The attributes of each `<link rel="stylesheet">`, as in `script_attributes`.
    #[default]
    pub style_attributes: BTreeMap<String, Value>,

    /// How [`React`](crate::React) renders in the server.
    pub ssr: ViteSsr,
}

/// How [`React`](crate::React) renders in the server, in `vite.ssr`. Only the build uses
/// it: while the Vite server runs, it is the one that renders.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_config::prelude::*;
/// use athenna_vite::prelude::*;
///
/// Config::set("vite.ssr.node", "/usr/local/bin/node")?;
/// Config::set("vite.ssr.timeout", 3.seconds())?;
///
/// assert_eq!(Config::get::<ViteConfig>().ssr.file, "build/ssr/ssr.mjs");
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct ViteSsr {
    /// The program that `npx vite build --ssr` writes.
    #[default("build/ssr/ssr.mjs".to_string())]
    pub file: String,

    /// The Node.js that runs it, version 20 or newer.
    #[default("node".to_string())]
    pub node: String,

    /// How long a render may take, and also the start of the program.
    #[default(Duration::from_secs(10))]
    pub timeout: Duration,
}

/// A path of the configuration: a relative one is inside the folder of the application.
pub(crate) fn full(path: &str) -> PathBuf {
    let own = StdPath::new(path);

    match own.is_absolute() {
        true => own.to_path_buf(),
        false => Path::pwd(own),
    }
}

impl Default for ViteConfig {
    /// The configuration of an application without a `#[config]` function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_vite::ViteConfig;
    ///
    /// assert_eq!(ViteConfig::default().assets_url, "/public/assets");
    /// ```
    fn default() -> Self {
        Self::from_env()
    }
}

impl ViteConfig {
    /// The attributes of a list of names and values.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_vite::ViteConfig;
    ///
    /// let attributes = ViteConfig::attributes([("crossorigin", "anonymous")]);
    ///
    /// assert_eq!(attributes["crossorigin"], "anonymous");
    /// ```
    pub fn attributes<N: Into<String>, V: Into<Value>>(
        attributes: impl IntoIterator<Item = (N, V)>,
    ) -> BTreeMap<String, Value> {
        attributes
            .into_iter()
            .map(|(name, value)| (name.into(), value.into()))
            .collect()
    }
}
