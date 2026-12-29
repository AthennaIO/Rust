use std::collections::BTreeMap;

use athenna_common::Path;
use athenna_config::{FromEnv, section};
use serde_json::Value;

/// The configuration of the views, in the section `view`.
///
/// Return it from a `#[config]` function to choose the folders of the templates, the
/// values every template sees and the components read when the application starts. A
/// relative path is inside the folder where the application runs.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_config::prelude::*;
/// use athenna_view::prelude::*;
/// use serde_json::json;
///
/// #[config]
/// fn view() -> ViewConfig {
///     ViewConfig {
///         named_disks: ViewConfig::paths([("emails", "resources/emails")]),
///         properties: ViewConfig::properties([("app_name", json!("Athenna"))]),
///         ..ViewConfig::default()
///     }
/// }
///
/// let view = Config::get::<ViewConfig>();
///
/// assert!(view.disk.ends_with("resources/views"));
/// assert_eq!(view.named_disks["emails"], "resources/emails");
/// ```
#[section("view")]
#[derive(Debug, Clone)]
pub struct ViewConfig {
    /// The folder of the disk `default`: the templates of a name without `disk::`, as
    /// `users/show`. Without it, `resources/views`.
    #[default(Path::views("").display().to_string())]
    pub disk: String,

    /// The other disks, by name: `admin` is the folder of `admin::users/show`.
    #[default]
    pub named_disks: BTreeMap<String, String>,

    /// The values every template sees, by name. The data of a render comes first.
    #[default]
    pub properties: BTreeMap<String, Value>,

    /// The components, by name, with the path of their file. Their files are read when the
    /// application starts.
    #[default]
    pub components: BTreeMap<String, String>,
}

impl Default for ViewConfig {
    /// The configuration of the environment, as when there is no `#[config]` function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::ViewConfig;
    ///
    /// assert!(ViewConfig::default().named_disks.is_empty());
    /// ```
    fn default() -> Self {
        Self::from_env()
    }
}

impl ViewConfig {
    /// The disks or the components of a list of names and paths.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::ViewConfig;
    ///
    /// let disks = ViewConfig::paths([("admin", "resources/admin")]);
    ///
    /// assert_eq!(disks["admin"], "resources/admin");
    /// ```
    pub fn paths<N: Into<String>, P: Into<String>>(
        paths: impl IntoIterator<Item = (N, P)>,
    ) -> BTreeMap<String, String> {
        paths
            .into_iter()
            .map(|(name, path)| (name.into(), path.into()))
            .collect()
    }

    /// The properties of a list of names and values.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::ViewConfig;
    /// use serde_json::json;
    ///
    /// let properties = ViewConfig::properties([("app_name", json!("Athenna"))]);
    ///
    /// assert_eq!(properties["app_name"], "Athenna");
    /// ```
    pub fn properties<N: Into<String>>(
        properties: impl IntoIterator<Item = (N, Value)>,
    ) -> BTreeMap<String, Value> {
        properties
            .into_iter()
            .map(|(name, value)| (name.into(), value))
            .collect()
    }
}
