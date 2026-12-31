use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock};

use athenna_config::Config;
use serde_json::Value;

use crate::config::ViteConfig;
use crate::manifest::{self, ViteChunk};
use crate::tags::{self, Given};
use crate::{ViteError, hot};

/// The files of the frontend: their URLs and the tags that load them.
///
/// The templates have the same as `@vite()`, `@viteReactRefresh()` and `asset()`.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_vite::prelude::*;
///
/// Config::set("vite.manifest_file", "tests/fixtures/manifest.json")?;
///
/// let tags = Vite::tags(["resources/app/admin.ts"])?;
///
/// assert_eq!(
///     tags,
///     r#"<script type="module" src="/public/assets/admin-Zx81Kq0w.js"></script>"#
/// );
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vite;

/// The file of a tag, which [`Vite::script_attributes()`] and [`Vite::style_attributes()`]
/// receive.
///
/// # Examples
///
/// ```
/// use athenna_vite::ViteAsset;
///
/// let asset = ViteAsset {
///     src: "resources/app/app.tsx".into(),
///     url: "/public/assets/app-B1cD2eF3.js".into(),
/// };
///
/// assert!(asset.url.starts_with("/public/assets/"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViteAsset {
    /// The path in the project, as `resources/app/app.tsx`.
    pub src: String,
    /// The URL of the tag.
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Script,
    Style,
}

type Change = Arc<dyn Fn(&ViteAsset) -> BTreeMap<String, Value> + Send + Sync>;

/// What the boot of the application gave to choose the attributes of each tag.
static SCRIPT: RwLock<Option<Change>> = RwLock::new(None);
static STYLE: RwLock<Option<Change>> = RwLock::new(None);

/// The attributes of the configuration, then the ones of the function of the application.
pub(crate) fn attributes(
    config: &ViteConfig,
    kind: Kind,
    src: &str,
    url: &str,
) -> BTreeMap<String, Value> {
    let (fixed, change) = match kind {
        Kind::Script => (&config.script_attributes, &SCRIPT),
        Kind::Style => (&config.style_attributes, &STYLE),
    };
    let change = change
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let mut attributes = fixed.clone();

    if let Some(change) = change {
        attributes.extend(change(&ViteAsset {
            src: src.into(),
            url: url.into(),
        }));
    }

    attributes
}

/// The URL of a file of the build.
pub(crate) fn url(config: &ViteConfig, file: &str) -> String {
    format!(
        "{}/{}",
        config.assets_url.trim_end_matches('/'),
        file.trim_start_matches('/')
    )
}

impl Vite {
    /// The tags of the entrypoints, as `@vite(['resources/app/app.tsx'])` writes them.
    ///
    /// # Errors
    ///
    /// When there is no build and the Vite server is not running, or the build does not
    /// have one of the entrypoints.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_config::prelude::*;
    /// use athenna_vite::prelude::*;
    ///
    /// Config::set("vite.manifest_file", "tests/fixtures/manifest.json")?;
    ///
    /// assert!(Vite::tags(["resources/app/admin.ts"])?.starts_with("<script"));
    /// assert!(Vite::tags(["resources/app/missing.ts"]).is_err());
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn tags<P: Into<String>>(
        entrypoints: impl IntoIterator<Item = P>,
    ) -> Result<String, ViteError> {
        Self::tags_with(entrypoints, BTreeMap::new())
    }

    /// The tags of the entrypoints, with attributes in each one.
    ///
    /// # Errors
    ///
    /// The same as [`Vite::tags()`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_config::prelude::*;
    /// use athenna_vite::prelude::*;
    ///
    /// Config::set("vite.manifest_file", "tests/fixtures/manifest.json")?;
    ///
    /// let attributes = ViteConfig::attributes([("nonce", "abc")]);
    /// let tags = Vite::tags_with(["resources/app/admin.ts"], attributes)?;
    ///
    /// assert!(tags.contains(r#"nonce="abc""#));
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn tags_with<P: Into<String>>(
        entrypoints: impl IntoIterator<Item = P>,
        attributes: BTreeMap<String, Value>,
    ) -> Result<String, ViteError> {
        let entrypoints: Vec<String> = entrypoints.into_iter().map(Into::into).collect();

        tags::entrypoints(
            &Config::get::<ViteConfig>(),
            &entrypoints,
            &Given::new(attributes),
        )
    }

    /// The script of `@viteReactRefresh()`, which must come before the entrypoints. It is
    /// empty when the Vite server is not running.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_vite::prelude::*;
    ///
    /// assert_eq!(Vite::react_refresh(), "");
    /// ```
    pub fn react_refresh() -> String {
        Self::react_refresh_with(BTreeMap::new())
    }

    /// The script of [`Vite::react_refresh()`], with attributes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_vite::prelude::*;
    ///
    /// let attributes = ViteConfig::attributes([("nonce", "abc")]);
    ///
    /// assert_eq!(Vite::react_refresh_with(attributes), "");
    /// ```
    pub fn react_refresh_with(attributes: BTreeMap<String, Value>) -> String {
        tags::react_refresh(&Config::get::<ViteConfig>(), &Given::new(attributes))
    }

    /// The URL of a file of the frontend, by its path in the project, as `asset()` gives it
    /// in a template.
    ///
    /// # Errors
    ///
    /// When there is no build and the Vite server is not running, or the build does not
    /// have the file.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_config::prelude::*;
    /// use athenna_vite::prelude::*;
    ///
    /// Config::set("vite.manifest_file", "tests/fixtures/manifest.json")?;
    ///
    /// assert_eq!(Vite::asset("resources/app/logo.png")?, "/public/assets/logo-Dk3Pq9Za.png");
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn asset(path: &str) -> Result<String, ViteError> {
        let config = Config::get::<ViteConfig>();

        if !config.enabled {
            return Ok(url(&config, path));
        }

        if let Some(server) = hot::url(&config) {
            return Ok(format!("{server}/{}", path.trim_start_matches('/')));
        }

        let manifest = manifest::read(&config)?;

        Ok(url(&config, &manifest::chunk(&manifest, path)?.file))
    }

    /// The URL of the Vite server, while it runs.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_vite::prelude::*;
    ///
    /// assert_eq!(Vite::server_url(), None);
    /// ```
    pub fn server_url() -> Option<String> {
        hot::url(&Config::get::<ViteConfig>())
    }

    /// The files of the build, by their paths in the project.
    ///
    /// # Errors
    ///
    /// When there is no build, or its manifest cannot be read.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_config::prelude::*;
    /// use athenna_vite::prelude::*;
    ///
    /// Config::set("vite.manifest_file", "tests/fixtures/manifest.json")?;
    ///
    /// assert!(Vite::manifest()?.contains_key("resources/app/app.tsx"));
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn manifest() -> Result<BTreeMap<String, ViteChunk>, ViteError> {
        Ok(manifest::read(&Config::get::<ViteConfig>())?
            .as_ref()
            .clone())
    }

    /// Choose the attributes of each `<script>` by its file. They come after the ones of
    /// `vite.script_attributes`. Call it in the boot of the application.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_config::prelude::*;
    /// use athenna_vite::prelude::*;
    ///
    /// Config::set("vite.manifest_file", "tests/fixtures/manifest.json")?;
    /// Vite::script_attributes(|asset| {
    ///     ViteConfig::attributes([("data-admin", asset.src.contains("admin"))])
    /// });
    ///
    /// assert!(Vite::tags(["resources/app/admin.ts"])?.contains(" data-admin "));
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn script_attributes(
        attributes: impl Fn(&ViteAsset) -> BTreeMap<String, Value> + Send + Sync + 'static,
    ) {
        *SCRIPT.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(attributes));
    }

    /// Choose the attributes of each `<link rel="stylesheet">` by its file, as
    /// [`Vite::script_attributes()`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_config::prelude::*;
    /// use athenna_vite::prelude::*;
    ///
    /// Config::set("vite.manifest_file", "tests/fixtures/manifest.json")?;
    /// Vite::style_attributes(|_| ViteConfig::attributes([("media", "screen")]));
    ///
    /// assert!(Vite::tags(["resources/app/site.css"])?.contains(r#"media="screen""#));
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn style_attributes(
        attributes: impl Fn(&ViteAsset) -> BTreeMap<String, Value> + Send + Sync + 'static,
    ) {
        *STYLE.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(attributes));
    }
}
