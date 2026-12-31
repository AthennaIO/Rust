use std::collections::BTreeMap;
use std::path::Path as StdPath;

use athenna_common::{Path, Secret};
use athenna_config::{FromEnv, section};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The configuration of the files, the section `storage`.
///
/// Without a `#[config]` function, it has the disks `fs`, in `Path::storage("")`, and
/// `fake`, which keeps the files in memory.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::Path;
/// use athenna_config::prelude::*;
/// use athenna_storage::prelude::*;
///
/// #[config]
/// fn storage() -> StorageConfig {
///     StorageConfig {
///         disks: StorageConfig::disks([
///             ("fs", DiskConfig::fs(Path::storage(""))),
///             ("fake", DiskConfig::fake()),
///             (
///                 "s3",
///                 DiskConfig::s3(env("AWS_S3_BUCKET_NAME", ""))
///                     .region(env("AWS_REGION", ""))
///                     .url(env("AWS_S3_PUBLIC_URL", ""))
///                     .credentials(env("AWS_ACCESS_KEY_ID", ""), env("AWS_SECRET_ACCESS_KEY", "")),
///             ),
///         ]),
///         ..StorageConfig::default()
///     }
/// }
///
/// let storage = Config::get::<StorageConfig>();
///
/// assert_eq!(storage.default, "fs");
/// assert_eq!(storage.disks["s3"].driver, "s3");
/// ```
#[section("storage")]
#[derive(Debug, Clone)]
pub struct StorageConfig {
    /// The disk of `Storage::put()` and the other methods of `Storage`, from `STORAGE_DISK`.
    #[env("STORAGE_DISK", default = "fs")]
    pub default: String,

    /// The disks, by name.
    #[default(StorageConfig::disks([
        ("fs", DiskConfig::fs(Path::storage(""))),
        ("fake", DiskConfig::fake()),
    ]))]
    pub disks: BTreeMap<String, DiskConfig>,
}

impl Default for StorageConfig {
    /// The configuration of the environment, as when there is no `#[config]` function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::StorageConfig;
    ///
    /// assert!(StorageConfig::default().disks.contains_key("fake"));
    /// ```
    fn default() -> Self {
        Self::from_env()
    }
}

impl StorageConfig {
    /// The disks of a list of names and disks.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{DiskConfig, StorageConfig};
    ///
    /// let disks = StorageConfig::disks([("uploads", DiskConfig::fs("storage/uploads"))]);
    ///
    /// assert_eq!(disks["uploads"].driver, "fs");
    /// ```
    pub fn disks<Name: Into<String>>(
        disks: impl IntoIterator<Item = (Name, DiskConfig)>,
    ) -> BTreeMap<String, DiskConfig> {
        disks
            .into_iter()
            .map(|(name, disk)| (name.into(), disk))
            .collect()
    }
}

/// Where the files of a disk are: the options of one disk of `storage.disks`.
///
/// Start it with its driver, as `DiskConfig::s3(bucket)`, and add the options. The texts
/// are `String`s, so `env("AWS_REGION", "")` reads them from the `.env` file, and a text
/// written in the code needs `.into()`. An empty text leaves the option out, so a variable
/// missing from `.env` in `credentials()` uses the credentials of the machine.
///
/// # Examples
///
/// ```
/// use athenna_storage::DiskConfig;
///
/// let disk = DiskConfig::s3("photos".into()).region("sa-east-1".into()).url("https://cdn.example.com".into());
///
/// assert_eq!(disk.bucket.as_deref(), Some("photos"));
/// assert_eq!(disk.region.as_deref(), Some("sa-east-1"));
/// ```
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DiskConfig {
    /// The driver, as `fs`, `s3` or `fake`.
    pub driver: String,
    /// For `fs`: the folder of the files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// The public address of the files, which `url()` joins with the key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// For `s3`: the bucket.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bucket: Option<String>,
    /// For `s3`: the region, as `us-east-1`. `AWS_REGION` when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// For `s3`: the address of a service that speaks the API of S3, as R2 or MinIO.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    /// For `s3`: the bucket goes in the path of the address, as MinIO needs, and not in
    /// its host.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_style: Option<bool>,
    /// For `s3`: the access key. The credentials of the machine when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<Secret<String>>,
    /// For `s3`: the secret of the access key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<Secret<String>>,
    /// For `fake`: every action fails with this message, as when S3 is down.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fail: Option<String>,
    /// For `fs`: the path where `http` serves the files, as `/documents`. Without
    /// `public`, only with a URL of `get_signed_url()`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mount: Option<String>,
    /// For `fs` with `mount`: anybody may read the files, and `url()` gives their address.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub public: bool,
    /// The options of a driver of the project, read with [`DiskConfig::read_option()`].
    #[serde(flatten)]
    pub options: BTreeMap<String, Value>,
}

impl DiskConfig {
    /// A disk of a driver, such as one that the project created with
    /// `DriverFactory::create_driver()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// let disk = DiskConfig::new("ftp").option("host", "ftp.example.com");
    ///
    /// assert_eq!(disk.driver, "ftp");
    /// ```
    pub fn new(driver: impl Into<String>) -> Self {
        Self {
            driver: driver.into(),
            ..Self::default()
        }
    }

    /// A disk in a folder of the machine.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// let disk = DiskConfig::fs("storage/uploads");
    ///
    /// assert_eq!(disk.root.as_deref(), Some("storage/uploads"));
    /// ```
    pub fn fs(root: impl AsRef<StdPath>) -> Self {
        Self {
            root: Some(root.as_ref().display().to_string()),
            ..Self::new("fs")
        }
    }

    /// A disk in a bucket of S3, or of a service that speaks its API. It needs the feature
    /// `s3`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// assert_eq!(DiskConfig::s3("photos".into()).driver, "s3");
    /// ```
    pub fn s3(bucket: String) -> Self {
        Self::new("s3").bucket(bucket)
    }

    /// A disk that keeps its files in memory, for the tests. Each disk has its own files,
    /// kept while the program runs.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// assert_eq!(DiskConfig::fake().driver, "fake");
    /// ```
    pub fn fake() -> Self {
        Self::new("fake")
    }

    /// The public address of the files, as a CDN, which `url()` joins with the key.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// let disk = DiskConfig::fs("storage/public").url("https://example.com/files".into());
    ///
    /// assert_eq!(disk.url.as_deref(), Some("https://example.com/files"));
    /// assert_eq!(DiskConfig::fake().url("".into()).url, None);
    /// ```
    pub fn url(mut self, url: String) -> Self {
        self.url = filled(url);
        self
    }

    /// Serve the files of `fs` with `http`, under a path, as `/documents`: a file opens only
    /// with a URL of `get_signed_url()`, or by anybody with [`public()`](Self::public). A
    /// route, and a file of `public/`, come before it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// let disk = DiskConfig::fs("storage/documents").mount("/documents");
    ///
    /// assert_eq!(disk.mount.as_deref(), Some("/documents"));
    /// ```
    pub fn mount(mut self, path: impl Into<String>) -> Self {
        self.mount = filled(path.into());
        self
    }

    /// Let anybody read the files of a disk with [`mount()`](Self::mount), so `url()` gives
    /// their address, as for the avatars of the users.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// let disk = DiskConfig::fs("storage/avatars").mount("/avatars").public();
    ///
    /// assert!(disk.public);
    /// ```
    pub fn public(mut self) -> Self {
        self.public = true;
        self
    }

    /// The folder of the files of `fs`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// assert_eq!(DiskConfig::fs("a").root("b").root.as_deref(), Some("b"));
    /// ```
    pub fn root(mut self, root: impl AsRef<StdPath>) -> Self {
        self.root = filled(root.as_ref().display().to_string());
        self
    }

    /// The bucket of `s3`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// let disk = DiskConfig::s3("photos".into()).bucket("videos".into());
    ///
    /// assert_eq!(disk.bucket.as_deref(), Some("videos"));
    /// ```
    pub fn bucket(mut self, bucket: String) -> Self {
        self.bucket = filled(bucket);
        self
    }

    /// The region of `s3`, as `us-east-1`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// assert_eq!(DiskConfig::s3("photos".into()).region("sa-east-1".into()).region.as_deref(), Some("sa-east-1"));
    /// ```
    pub fn region(mut self, region: String) -> Self {
        self.region = filled(region);
        self
    }

    /// The address of a service that speaks the API of S3, as R2 or MinIO.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// let disk = DiskConfig::s3("photos".into()).endpoint("http://localhost:9000".into()).path_style();
    ///
    /// assert_eq!(disk.endpoint.as_deref(), Some("http://localhost:9000"));
    /// ```
    pub fn endpoint(mut self, endpoint: String) -> Self {
        self.endpoint = filled(endpoint);
        self
    }

    /// Put the bucket in the path of the address, as MinIO needs, and not in its host.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// assert_eq!(DiskConfig::s3("photos".into()).path_style().path_style, Some(true));
    /// ```
    pub fn path_style(mut self) -> Self {
        self.path_style = Some(true);
        self
    }

    /// The access key and its secret. Without them, as when both are empty, the driver uses
    /// the credentials of the machine: the variables `AWS_*` and the role of the server.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// let disk = DiskConfig::s3("photos".into()).credentials("AKIA".into(), "s3cr3t".into());
    ///
    /// assert!(!format!("{disk:?}").contains("s3cr3t"));
    /// assert!(DiskConfig::s3("photos".into()).credentials("".into(), "".into()).key.is_none());
    /// ```
    pub fn credentials(mut self, key: String, secret: String) -> Self {
        self.key = filled(key).map(Secret::new);
        self.secret = filled(secret).map(Secret::new);
        self
    }

    /// Make every action of a `fake` disk fail with this message, as when S3 is down.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// let disk = DiskConfig::fake().fail("bucket down");
    ///
    /// assert_eq!(disk.fail.as_deref(), Some("bucket down"));
    /// ```
    pub fn fail(mut self, message: impl Into<String>) -> Self {
        self.fail = Some(message.into());
        self
    }

    /// An option of a driver of the project.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// let disk = DiskConfig::new("ftp").option("port", 21);
    ///
    /// assert_eq!(disk.read_option::<u16>("port"), Some(21));
    /// ```
    pub fn option(mut self, name: impl Into<String>, value: impl Serialize) -> Self {
        self.options.insert(
            name.into(),
            serde_json::to_value(value).unwrap_or(Value::Null),
        );
        self
    }

    /// Read an option of [`DiskConfig::option()`], with its type. `None` when it does not
    /// exist or has another type.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DiskConfig;
    ///
    /// let disk = DiskConfig::new("ftp").option("host", "ftp.example.com");
    ///
    /// assert_eq!(disk.read_option::<String>("host").as_deref(), Some("ftp.example.com"));
    /// assert_eq!(disk.read_option::<u16>("host"), None);
    /// ```
    pub fn read_option<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        self.options
            .get(name)
            .and_then(|value| serde_json::from_value(value.clone()).ok())
    }
}

/// `None` for an empty text, as an `env()` without the variable.
fn filled(value: String) -> Option<String> {
    match value.is_empty() {
        true => None,
        false => Some(value),
    }
}
