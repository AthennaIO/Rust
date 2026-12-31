use std::io::{ErrorKind, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use athenna_common::Url;
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::{
    DiskConfig, Driver, FileStream, ListFile, ListOptions, ListResult, PutOptions,
    PutStreamOptions, ReadRange, SignedUrlMethod, SignedUrlOptions, SignedUrlResult, StatResult,
    StorageError,
};

/// What a part of the path of a URL encodes, so a key keeps its folders and nothing else
/// changes the path.
const SEGMENT: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'/')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'[')
    .add(b']')
    .add(b'\\')
    .add(b'^')
    .add(b'|');

/// What a value of the query encodes: all but letters, digits and `-._~`.
const QUERY: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// The end of the name of a file still being written. `list()` leaves these files out.
const TEMPORARY: &str = ".athenna-tmp";

/// The number of the next file being written, so two writes never share a name.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// The driver `fs`: the files are in a folder of the machine, the `root` of the disk.
///
/// No key reaches a file outside the root, not even through a symbolic link. A file is
/// first written beside its place and then renamed over it, so a reader never sees half
/// of it, and a failed write keeps the file that was there.
///
/// # Examples
///
/// ```
/// use athenna_storage::{DiskConfig, FsDriver};
///
/// let driver = FsDriver::new("public", &DiskConfig::fs("storage/public")).unwrap();
///
/// assert!(driver.root().ends_with("storage/public"));
/// ```
#[derive(Debug, Clone)]
pub struct FsDriver {
    root: PathBuf,
    url: Option<String>,
    /// The path where `http` serves the files, as `/documents`.
    mount: Option<String>,
    public: bool,
}

impl FsDriver {
    /// The driver of a disk with a `root`.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::MissingOption`] when the disk has no `root`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{DiskConfig, FsDriver};
    ///
    /// assert!(FsDriver::new("public", &DiskConfig::fs("storage/public")).is_ok());
    /// assert!(FsDriver::new("public", &DiskConfig::new("fs")).is_err());
    /// ```
    pub fn new(_disk: &str, config: &DiskConfig) -> Result<Self, StorageError> {
        let root = config.root.as_deref().ok_or(StorageError::MissingOption {
            driver: "fs".into(),
            option: "root",
        })?;

        Ok(Self {
            root: PathBuf::from(root),
            url: config.url.clone(),
            mount: config.mount.as_deref().map(crate::framework::mount_path),
            public: config.public,
        })
    }

    /// The folder of the files.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{DiskConfig, FsDriver};
    ///
    /// let driver = FsDriver::new("public", &DiskConfig::fs("/var/files")).unwrap();
    ///
    /// assert_eq!(driver.root(), std::path::Path::new("/var/files"));
    /// ```
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The real path of the root, without links. `None` when it does not exist.
    async fn real_root(&self) -> Result<Option<PathBuf>, StorageError> {
        match fs::canonicalize(&self.root).await {
            Ok(root) => Ok(Some(root)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(StorageError::io("", &error)),
        }
    }

    /// The real path of a file that exists, inside the root.
    async fn existing(&self, key: &str) -> Result<PathBuf, StorageError> {
        let not_found = || StorageError::NotFound { key: key.into() };
        let root = self.real_root().await?.ok_or_else(not_found)?;
        let path = fs::canonicalize(root.join(key))
            .await
            .map_err(|error| read_error(key, &error))?;

        inside(key, &path, &root)?;

        match fs::metadata(&path).await {
            Ok(metadata) if metadata.is_file() => Ok(path),
            Ok(_) => Err(not_found()),
            Err(error) => Err(read_error(key, &error)),
        }
    }

    /// The path where a file is written, inside the root, with its folders created.
    async fn writable(&self, key: &str) -> Result<PathBuf, StorageError> {
        fs::create_dir_all(&self.root)
            .await
            .map_err(|error| StorageError::io(key, &error))?;

        let root = fs::canonicalize(&self.root)
            .await
            .map_err(|error| StorageError::io(key, &error))?;
        let path = root.join(key);
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(StorageError::InvalidKey {
                key: key.into(),
                reason: "it has no name",
            });
        };

        // Check the folders that exist before creating the others, so a link never makes
        // folders outside the root.
        let mut ancestor = parent;

        while fs::symlink_metadata(ancestor).await.is_err() {
            ancestor = ancestor.parent().unwrap_or(&root);
        }

        let real = fs::canonicalize(ancestor)
            .await
            .map_err(|error| StorageError::io(key, &error))?;

        inside(key, &real, &root)?;
        fs::create_dir_all(parent)
            .await
            .map_err(|error| StorageError::io(key, &error))?;

        let parent = fs::canonicalize(parent)
            .await
            .map_err(|error| StorageError::io(key, &error))?;

        inside(key, &parent, &root)?;

        Ok(parent.join(name))
    }

    /// Write a file beside its place and rename it over the place, so the place has the
    /// old file or the new one, never half of it.
    async fn write(
        &self,
        key: &str,
        path: &Path,
        fill: impl AsyncFnOnce(&mut File) -> Result<(), StorageError>,
    ) -> Result<(), StorageError> {
        let temporary = Temporary::beside(path);
        let mut file = File::create(&temporary.0)
            .await
            .map_err(|error| StorageError::io(key, &error))?;

        fill(&mut file).await?;
        file.flush()
            .await
            .map_err(|error| StorageError::io(key, &error))?;
        drop(file);

        fs::rename(&temporary.0, path)
            .await
            .map_err(|error| StorageError::io(key, &error))?;
        temporary.keep();

        Ok(())
    }
}

/// A file being written, deleted if the write fails.
struct Temporary(PathBuf);

impl Temporary {
    fn beside(path: &Path) -> Self {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let number = NEXT.fetch_add(1, Ordering::Relaxed);

        Self(path.with_file_name(format!(
            ".{name}.{}-{number}{TEMPORARY}",
            std::process::id()
        )))
    }

    /// The file was renamed to its place: nothing to delete.
    fn keep(mut self) {
        self.0 = PathBuf::new();
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

/// Fails when a real path is outside the real root, as through a link.
fn inside(key: &str, path: &Path, root: &Path) -> Result<(), StorageError> {
    match path.starts_with(root) {
        true => Ok(()),
        false => Err(StorageError::InvalidKey {
            key: key.into(),
            reason: "it leaves the disk through a link",
        }),
    }
}

/// The error of a read: a folder is not a file.
fn read_error(key: &str, error: &std::io::Error) -> StorageError {
    match error.kind() {
        ErrorKind::IsADirectory | ErrorKind::NotADirectory => {
            StorageError::NotFound { key: key.into() }
        }
        _ => StorageError::io(key, error),
    }
}

impl Driver for FsDriver {
    async fn stat(&self, key: &str) -> Result<StatResult, StorageError> {
        let path = self.existing(key).await?;
        let metadata = fs::metadata(&path)
            .await
            .map_err(|error| read_error(key, &error))?;
        let mut stat = StatResult::new(key, metadata.len());

        stat.last_modified = metadata.modified().ok();

        Ok(stat)
    }

    async fn get_stream(
        &self,
        key: &str,
        range: Option<ReadRange>,
    ) -> Result<FileStream, StorageError> {
        let path = self.existing(key).await?;
        let mut file = File::open(&path)
            .await
            .map_err(|error| read_error(key, &error))?;
        let Some(range) = range else {
            return Ok(FileStream::new(file));
        };

        file.seek(SeekFrom::Start(range.start))
            .await
            .map_err(|error| read_error(key, &error))?;

        Ok(match range.end {
            Some(end) => FileStream::new(file.take(end.saturating_sub(range.start))),
            None => FileStream::new(file),
        })
    }

    async fn put(
        &self,
        key: &str,
        content: Vec<u8>,
        _options: PutOptions,
    ) -> Result<(), StorageError> {
        let path = self.writable(key).await?;

        self.write(key, &path, async |file: &mut File| {
            file.write_all(&content)
                .await
                .map_err(|error| StorageError::io(key, &error))
        })
        .await
    }

    async fn put_stream(
        &self,
        key: &str,
        mut stream: FileStream,
        options: PutStreamOptions,
    ) -> Result<(), StorageError> {
        let path = self.writable(key).await?;

        self.write(key, &path, async |file: &mut File| {
            let mut buffer = vec![0; 64 * 1024];
            let mut loaded = 0;

            loop {
                let read = stream
                    .read(&mut buffer)
                    .await
                    .map_err(|error| StorageError::io(key, &error))?;

                let Some(chunk) = buffer.get(..read).filter(|chunk| !chunk.is_empty()) else {
                    return Ok(());
                };

                file.write_all(chunk)
                    .await
                    .map_err(|error| StorageError::io(key, &error))?;
                loaded += read as u64;
                options.progress(loaded);
            }
        })
        .await
    }

    async fn copy(&self, from: &str, to: &str) -> Result<(), StorageError> {
        let source = self.existing(from).await?;
        let target = self.writable(to).await?;
        let temporary = Temporary::beside(&target);

        fs::copy(&source, &temporary.0)
            .await
            .map_err(|error| StorageError::io(to, &error))?;
        fs::rename(&temporary.0, &target)
            .await
            .map_err(|error| StorageError::io(to, &error))?;
        temporary.keep();

        Ok(())
    }

    async fn move_to(&self, from: &str, to: &str) -> Result<(), StorageError> {
        let source = self.existing(from).await?;
        let target = self.writable(to).await?;

        if source == target {
            return Ok(());
        }

        match fs::rename(&source, &target).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::CrossesDevices => {
                self.copy(from, to).await?;
                self.delete(from).await
            }
            Err(error) => Err(StorageError::io(to, &error)),
        }
    }

    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        let Some(root) = self.real_root().await? else {
            return Ok(());
        };
        let path = root.join(key);
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Ok(());
        };
        let parent = match fs::canonicalize(parent).await {
            Ok(parent) => parent,
            Err(_) => return Ok(()),
        };

        inside(key, &parent, &root)?;

        let path = parent.join(name);

        match fs::symlink_metadata(&path).await {
            Ok(metadata) if !metadata.is_dir() => {
                fs::remove_file(&path)
                    .await
                    .or_else(|error| match error.kind() {
                        ErrorKind::NotFound => Ok(()),
                        _ => Err(StorageError::io(key, &error)),
                    })
            }
            _ => Ok(()),
        }
    }

    async fn delete_all(&self, prefix: &str) -> Result<(), StorageError> {
        let Some(root) = self.real_root().await? else {
            return Ok(());
        };

        if prefix.is_empty() {
            let mut entries = fs::read_dir(&root)
                .await
                .map_err(|error| StorageError::io(prefix, &error))?;

            while let Some(entry) = entries
                .next_entry()
                .await
                .map_err(|error| StorageError::io(prefix, &error))?
            {
                remove(prefix, &entry.path()).await?;
            }

            return Ok(());
        }

        let path = root.join(prefix);
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Ok(());
        };
        let parent = match fs::canonicalize(parent).await {
            Ok(parent) => parent,
            Err(_) => return Ok(()),
        };

        inside(prefix, &parent, &root)?;

        let folder = parent.join(name);

        match fs::symlink_metadata(&folder).await {
            Ok(metadata) if metadata.is_dir() => remove(prefix, &folder).await,
            _ => Ok(()),
        }
    }

    async fn list(&self, prefix: &str, options: ListOptions) -> Result<ListResult, StorageError> {
        let Some(root) = self.real_root().await? else {
            return Ok(ListResult::default());
        };
        let folder = match fs::canonicalize(root.join(prefix)).await {
            Ok(folder) => folder,
            Err(_) => return Ok(ListResult::default()),
        };

        inside(prefix, &folder, &root)?;

        let start = prefix.to_string();
        let mut keys = tokio::task::spawn_blocking(move || walk(&folder, &start))
            .await
            .map_err(|_| StorageError::Io {
                key: prefix.into(),
                reason: "the list of the folder stopped".into(),
            })?;

        keys.sort_unstable();

        let cursor = options.cursor.as_deref().unwrap_or_default();
        let after = keys.into_iter().filter(|key| key.as_str() > cursor);
        let (keys, next_cursor) = super::page(after, String::as_str, options.limit);
        let mut files = Vec::with_capacity(keys.len());

        for key in keys {
            let Ok(metadata) = fs::symlink_metadata(root.join(&key)).await else {
                continue;
            };
            let mut file = ListFile::new(key, metadata.len());

            file.last_modified = metadata.modified().ok();
            files.push(file);
        }

        Ok(ListResult::new(files, next_cursor))
    }

    fn url(&self, key: &str) -> Result<String, StorageError> {
        match (&self.url, &self.mount) {
            (Some(url), _) => Ok(Url::join(url, key)),
            (None, Some(mount)) if self.public => {
                Ok(format!("{}{}", app_url(), self.path(mount, key)))
            }
            _ => Err(StorageError::NotSupported {
                driver: "fs".into(),
                method: "url",
            }),
        }
    }

    async fn get_signed_url(
        &self,
        key: &str,
        options: SignedUrlOptions,
    ) -> Result<SignedUrlResult, StorageError> {
        let unsupported = |method| StorageError::NotSupported {
            driver: "fs".into(),
            method,
        };
        let Some(mount) = &self.mount else {
            return Err(unsupported("get_signed_url without a mount"));
        };

        if options.method != SignedUrlMethod::Get {
            return Err(unsupported("get_signed_url with PUT"));
        }

        let too_long = || StorageError::Sign {
            reason: "the time is too long for the clock".into(),
        };
        let expires_at = SystemTime::now()
            .checked_add(options.expires_in)
            .ok_or_else(too_long)?
            .duration_since(UNIX_EPOCH)
            .map_err(|_| too_long())?
            .as_secs();
        let mut url = self.path(mount, key);
        let mut asked = Vec::new();

        if let Some(content_type) = &options.response_content_type {
            asked.push(format!(
                "response-content-type={}",
                percent_encoding::utf8_percent_encode(content_type, QUERY)
            ));
        }

        if let Some(disposition) = &options.content_disposition {
            asked.push(format!(
                "response-content-disposition={}",
                percent_encoding::utf8_percent_encode(disposition, QUERY)
            ));
        }

        if !asked.is_empty() {
            url.push('?');
            url.push_str(&asked.join("&"));
        }

        let signed = athenna_crypt::framework::sign_url(
            crate::framework::SIGNED_URL,
            &url,
            Some(expires_at),
        )
        .map_err(|error| StorageError::Sign {
            reason: error.to_string(),
        })?;

        Ok(SignedUrlResult::new(
            format!("{}{signed}", app_url()),
            SignedUrlMethod::Get,
            key,
            options.expires_at(),
        ))
    }

    fn parse_url(&self, url: &str) -> Option<String> {
        super::parse_url(url, self.url.as_deref())
    }
}

impl FsDriver {
    /// The path of a file under the mount, as `/documents/reports/2026%20q1.pdf`.
    fn path(&self, mount: &str, key: &str) -> String {
        let mut path = mount.trim_end_matches('/').to_string();

        for part in key.split('/').filter(|part| !part.is_empty()) {
            path.push('/');
            path.extend(percent_encoding::utf8_percent_encode(part, SEGMENT));
        }

        path
    }
}

/// The address of the application, `APP_URL`, without its last `/`.
fn app_url() -> String {
    athenna_config::Config::get::<athenna_config::App>()
        .url
        .trim_end_matches('/')
        .to_string()
}

/// Delete a file, a link or a folder with all inside it. `remove_dir_all()` never follows
/// the links inside the folder.
async fn remove(key: &str, path: &Path) -> Result<(), StorageError> {
    let removed = match fs::symlink_metadata(path).await {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path).await,
        Ok(_) => fs::remove_file(path).await,
        Err(error) => Err(error),
    };

    match removed {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(StorageError::io(key, &error)),
        _ => Ok(()),
    }
}

/// The keys of the files of a folder and of its folders. Links and files being written
/// are left out, so a list never leaves the root.
fn walk(folder: &Path, prefix: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut folders = vec![(folder.to_path_buf(), prefix.to_string())];

    while let Some((folder, prefix)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };

        for entry in entries.flatten() {
            let (Ok(kind), Some(name)) = (
                entry.file_type(),
                entry.file_name().to_str().map(String::from),
            ) else {
                continue;
            };
            let key = match prefix.is_empty() {
                true => name.clone(),
                false => format!("{prefix}/{name}"),
            };

            if kind.is_dir() {
                folders.push((entry.path(), key));
            } else if kind.is_file() && !(name.starts_with('.') && name.ends_with(TEMPORARY)) {
                keys.push(key);
            }
        }
    }

    keys
}
