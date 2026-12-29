use std::future::{Future, IntoFuture};
use std::path::{Path as StdPath, PathBuf};
use std::pin::Pin;
use std::time::SystemTime;

use globset::GlobMatcher;
use serde::Serialize;

use crate::file::{FileLoad, absolute, iso};
use crate::{CommonError, File, Parser, Str};

/// A folder of the disk, with its files and folders.
///
/// Creating it touches nothing: [`Folder::load`] reads the folder, and creates it when
/// it does not exist. Every method that touches the disk has a `_sync` twin for code
/// that is not async.
///
/// A relative path starts in the folder where the program runs.
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
///
/// # async fn run() -> Result<()> {
/// let views = Folder::new(Path::views("")).load().await?;
///
/// for file in views.get_files_by_pattern("**/*.html").await? {
///     println!("{}", file.path.display());
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    /// The folder that has this one.
    pub dir: PathBuf,
    /// The name of the folder.
    pub name: String,
    /// The name of the folder, the same as `name`.
    pub base: String,
    /// The whole path.
    pub path: PathBuf,
    /// The files inside it, after it is loaded.
    pub files: Vec<File>,
    /// The folders inside it, after it is loaded with `with_sub`.
    pub folders: Vec<Folder>,
    /// When it was created. Some systems do not tell it.
    #[serde(serialize_with = "iso")]
    pub created_at: Option<SystemTime>,
    /// When it was last read.
    #[serde(serialize_with = "iso")]
    pub accessed_at: Option<SystemTime>,
    /// When it was last changed.
    #[serde(serialize_with = "iso")]
    pub modified_at: Option<SystemTime>,
    /// The size of all its files, such as `1.5MB`, after it is loaded.
    pub folder_size: Option<String>,
    /// Whether the folder exists.
    pub folder_exists: bool,
    /// Whether it was made by [`Folder::copy`].
    pub is_copy: bool,
    /// The folder it was created with.
    pub original_dir: PathBuf,
    /// The name it was created with, before [`Folder::mocked_values`].
    pub original_name: String,
    /// The same as `original_name`.
    pub original_base: String,
    /// The path it was created with.
    pub original_path: PathBuf,
    /// Whether the original path existed when it was created.
    pub original_folder_exists: bool,
}

/// What [`Folder::load`] reads, which [`FolderLoad::without_sub`] and
/// [`FolderLoad::with_content`] change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reading {
    sub: bool,
    content: bool,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            sub: true,
            content: false,
        }
    }
}

/// The reading of a folder, which returns the bytes of its files.
type Loading<'a> = Pin<Box<dyn Future<Output = Result<u64, CommonError>> + Send + 'a>>;

impl Folder {
    /// A folder in this path. Nothing is read yet.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let folder = Folder::new("/app/src/models");
    ///
    /// assert_eq!(folder.name, "models");
    /// ```
    pub fn new(path: impl AsRef<StdPath>) -> Self {
        let path = absolute(path.as_ref());
        let dir = path.parent().map(StdPath::to_path_buf).unwrap_or_default();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let exists = path.is_dir();

        Self {
            original_dir: dir.clone(),
            original_name: name.clone(),
            original_base: name.clone(),
            original_path: path.clone(),
            original_folder_exists: exists,
            base: name.clone(),
            dir,
            name,
            path,
            files: Vec::new(),
            folders: Vec::new(),
            created_at: None,
            accessed_at: None,
            modified_at: None,
            folder_size: None,
            folder_exists: exists,
            is_copy: false,
        }
    }

    /// Give the folder a random name, when it does not exist yet.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let folder = Folder::new("/app/storage/new").mocked_values();
    ///
    /// assert_ne!(folder.name, "new");
    /// ```
    #[must_use]
    pub fn mocked_values(mut self) -> Self {
        if self.original_folder_exists {
            return self;
        }

        self.name = Str::random(16);
        self.base = self.name.clone();
        self.path = self.dir.join(&self.name);
        self
    }

    /// Convert to JSON, with the keys in camel case and the dates as ISO texts in UTC, such
    /// as `2024-01-31T12:00:00.000Z`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let json = Folder::new("/app/src/models").to_json();
    ///
    /// assert_eq!(json["name"], "models");
    /// assert_eq!(json["files"], json!([]));
    /// ```
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// Whether a folder exists in this path. A file is not a folder.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() {
    /// assert!(Folder::exists("src").await);
    /// # }
    /// ```
    pub async fn exists(path: impl AsRef<StdPath>) -> bool {
        tokio::fs::metadata(absolute(path.as_ref()))
            .await
            .is_ok_and(|metadata| metadata.is_dir())
    }

    /// The same as [`Folder::exists`], but it blocks the thread until it ends.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Folder::exists_sync("src"));
    /// ```
    pub fn exists_sync(path: impl AsRef<StdPath>) -> bool {
        absolute(path.as_ref()).is_dir()
    }

    /// Whether the path is a folder.
    ///
    /// # Errors
    ///
    /// Fails when nothing exists in the path.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// assert!(Folder::is_folder("src").await?);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn is_folder(path: impl AsRef<StdPath>) -> Result<bool, CommonError> {
        let path = absolute(path.as_ref());
        let metadata = tokio::fs::metadata(&path)
            .await
            .map_err(|error| CommonError::io(&path, &error))?;

        Ok(metadata.is_dir())
    }

    /// The same as [`Folder::is_folder`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when nothing exists in the path.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(!Folder::is_folder_sync("Cargo.toml").unwrap());
    /// ```
    pub fn is_folder_sync(path: impl AsRef<StdPath>) -> Result<bool, CommonError> {
        let path = absolute(path.as_ref());
        let metadata = std::fs::metadata(&path).map_err(|error| CommonError::io(&path, &error))?;

        Ok(metadata.is_dir())
    }

    /// The size in bytes of all the files inside a folder, and inside its folders. Links
    /// are not counted.
    ///
    /// # Errors
    ///
    /// Fails when the folder does not exist, or when the system refuses to read it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// println!("{}", Parser::size_to_byte(Folder::folder_size(Path::storage("")).await?));
    /// # Ok(())
    /// # }
    /// ```
    pub async fn folder_size(path: impl AsRef<StdPath>) -> Result<u64, CommonError> {
        let path = absolute(path.as_ref());
        let mut size = 0;
        let mut pending = vec![path];

        while let Some(folder) = pending.pop() {
            let mut entries = tokio::fs::read_dir(&folder)
                .await
                .map_err(|error| CommonError::io(&folder, &error))?;

            while let Some(entry) = entries
                .next_entry()
                .await
                .map_err(|error| CommonError::io(&folder, &error))?
            {
                let kind = entry
                    .file_type()
                    .await
                    .map_err(|error| CommonError::io(&entry.path(), &error))?;

                if kind.is_dir() {
                    pending.push(entry.path());
                } else if kind.is_file() {
                    size += entry.metadata().await.map_or(0, |metadata| metadata.len());
                }
            }
        }

        Ok(size)
    }

    /// The same as [`Folder::folder_size`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the folder does not exist, or when the system refuses to read it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Folder::folder_size_sync("src").unwrap() > 0);
    /// ```
    pub fn folder_size_sync(path: impl AsRef<StdPath>) -> Result<u64, CommonError> {
        let path = absolute(path.as_ref());
        let mut size = 0;
        let mut pending = vec![path];

        while let Some(folder) = pending.pop() {
            let entries =
                std::fs::read_dir(&folder).map_err(|error| CommonError::io(&folder, &error))?;

            for entry in entries {
                let entry = entry.map_err(|error| CommonError::io(&folder, &error))?;
                let kind = entry
                    .file_type()
                    .map_err(|error| CommonError::io(&entry.path(), &error))?;

                if kind.is_dir() {
                    pending.push(entry.path());
                } else if kind.is_file() {
                    size += entry.metadata().map_or(0, |metadata| metadata.len());
                }
            }
        }

        Ok(size)
    }

    /// Remove a folder and all it has, when it exists. A folder that does not exist is
    /// not an error.
    ///
    /// # Errors
    ///
    /// Fails when the system refuses to remove it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// Folder::safe_remove(Path::storage("cache")).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn safe_remove(path: impl AsRef<StdPath>) -> Result<(), CommonError> {
        let path = absolute(path.as_ref());

        match tokio::fs::remove_dir_all(&path).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(CommonError::io(&path, &error))
            }
            _ => Ok(()),
        }
    }

    /// The same as [`Folder::safe_remove`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the system refuses to remove it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// Folder::safe_remove_sync(Path::storage("cache")).unwrap();
    /// ```
    pub fn safe_remove_sync(path: impl AsRef<StdPath>) -> Result<(), CommonError> {
        let path = absolute(path.as_ref());

        match std::fs::remove_dir_all(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(CommonError::io(&path, &error))
            }
            _ => Ok(()),
        }
    }

    /// Read the folder with all its files and folders, without their content. When it
    /// does not exist, it is created with the folders before it.
    ///
    /// It runs with `.await`. Its options come after it, as in
    /// `load().without_sub().with_content()`, and [`FolderLoad::sync`] runs it without
    /// `.await`.
    ///
    /// # Errors
    ///
    /// Fails when the system refuses to read or create it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let models = Folder::new(Path::models("")).load().await?;
    /// let stubs = Folder::new(Path::stubs("")).load().with_content().await?;
    ///
    /// println!("{} models", models.files.len());
    /// # Ok(())
    /// # }
    /// ```
    pub fn load(self) -> FolderLoad {
        FolderLoad {
            folder: self,
            reading: Reading::default(),
        }
    }

    /// The same as [`Folder::load`], but it blocks the thread until it ends. With options,
    /// write `load()`, the options and then [`FolderLoad::sync`].
    ///
    /// # Errors
    ///
    /// Fails when the system refuses to read or create it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let src = Folder::new("src").load_sync().unwrap();
    ///
    /// assert!(!src.files.is_empty());
    /// ```
    pub fn load_sync(self) -> Result<Self, CommonError> {
        self.load().sync()
    }

    /// Create the folder when it does not exist, and read it as `reading` says.
    async fn load_with(mut self, reading: Reading) -> Result<Self, CommonError> {
        if !self.folder_exists {
            tokio::fs::create_dir_all(&self.path)
                .await
                .map_err(|error| CommonError::io(&self.path, &error))?;
            self.folder_exists = true;
        }

        self.read(reading).await?;

        Ok(self)
    }

    /// The same as [`Folder::load_with`], blocking the thread.
    fn load_with_sync(mut self, reading: Reading) -> Result<Self, CommonError> {
        if !self.folder_exists {
            std::fs::create_dir_all(&self.path)
                .map_err(|error| CommonError::io(&self.path, &error))?;
            self.folder_exists = true;
        }

        self.read_sync(reading)?;

        Ok(self)
    }

    /// Remove the folder and all it has.
    ///
    /// # Errors
    ///
    /// Fails with [`CommonError::NotFoundFolder`] when it does not exist, or when the
    /// system refuses to remove it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// Folder::new(Path::storage("cache")).remove().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn remove(&mut self) -> Result<(), CommonError> {
        self.ensure_exists()?;
        tokio::fs::remove_dir_all(&self.path)
            .await
            .map_err(|error| CommonError::io(&self.path, &error))?;
        self.forget();

        Ok(())
    }

    /// The same as [`Folder::remove`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when it does not exist, or when the system refuses to remove it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// Folder::new(Path::storage("cache")).remove_sync().unwrap();
    /// ```
    pub fn remove_sync(&mut self) -> Result<(), CommonError> {
        self.ensure_exists()?;
        std::fs::remove_dir_all(&self.path).map_err(|error| CommonError::io(&self.path, &error))?;
        self.forget();

        Ok(())
    }

    /// Copy the folder and all it has to another path, creating the folders before it.
    ///
    /// # Errors
    ///
    /// Fails when the folder does not exist, or when the system refuses to copy it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let copy = Folder::new(Path::stubs("")).copy(Path::vm_tmp("stubs")).await?;
    ///
    /// assert!(copy.is_copy);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn copy(&self, path: impl AsRef<StdPath>) -> Result<Self, CommonError> {
        let target = absolute(path.as_ref());

        self.ensure_exists()?;
        self.ensure_outside(&target)?;
        copy_tree(self.path.clone(), target.clone()).await?;

        let mut copy = Self::new(&target).load().await?;

        copy.is_copy = true;
        Ok(copy)
    }

    /// The same as [`Folder::copy`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the folder does not exist, or when the system refuses to copy it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// let copy = Folder::new(Path::stubs("")).copy_sync(Path::vm_tmp("stubs")).unwrap();
    /// ```
    pub fn copy_sync(&self, path: impl AsRef<StdPath>) -> Result<Self, CommonError> {
        let target = absolute(path.as_ref());

        self.ensure_exists()?;
        self.ensure_outside(&target)?;
        copy_tree_sync(&self.path, &target)?;

        let mut copy = Self::new(&target).load_sync()?;

        copy.is_copy = true;
        Ok(copy)
    }

    /// Move the folder and all it has to another path, creating the folders before it.
    /// It is not called `move`, because Rust keeps that word for itself.
    ///
    /// # Errors
    ///
    /// Fails when the folder does not exist, when the path is inside it, when a folder
    /// with files is already in the path, or when the system refuses to move it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let folder = Folder::new(Path::vm_tmp("upload")).move_to(Path::storage("upload")).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn move_to(self, path: impl AsRef<StdPath>) -> Result<Self, CommonError> {
        let target = absolute(path.as_ref());

        self.ensure_exists()?;
        self.ensure_outside(&target)?;
        crate::file::create_parent(&target).await?;

        // Another disk cannot rename, so the folder is copied and removed. Any other
        // failure, such as a folder that is already there, is returned as it is.
        if let Err(error) = tokio::fs::rename(&self.path, &target).await {
            if error.kind() != std::io::ErrorKind::CrossesDevices {
                return Err(CommonError::io(&target, &error));
            }

            copy_tree(self.path.clone(), target.clone()).await?;
            tokio::fs::remove_dir_all(&self.path)
                .await
                .map_err(|error| CommonError::io(&self.path, &error))?;
        }

        Self::new(&target).load().await
    }

    /// The same as [`Folder::move_to`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the folder does not exist, or when the system refuses to move it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// let folder = Folder::new(Path::vm_tmp("upload")).move_to_sync(Path::storage("upload")).unwrap();
    /// ```
    pub fn move_to_sync(self, path: impl AsRef<StdPath>) -> Result<Self, CommonError> {
        let target = absolute(path.as_ref());

        self.ensure_exists()?;
        self.ensure_outside(&target)?;
        crate::file::create_parent_sync(&target)?;

        if let Err(error) = std::fs::rename(&self.path, &target) {
            if error.kind() != std::io::ErrorKind::CrossesDevices {
                return Err(CommonError::io(&target, &error));
            }

            copy_tree_sync(&self.path, &target)?;
            std::fs::remove_dir_all(&self.path)
                .map_err(|error| CommonError::io(&self.path, &error))?;
        }

        Self::new(&target).load_sync()
    }

    /// The files inside the folder, and inside its folders, whose path from this folder
    /// matches a pattern: `**/*.rs`, `models/*.rs` or `**/*.{yml,yaml}`. Use `**/*` for
    /// all of them.
    ///
    /// It reads the disk again, so it finds files created after [`Folder::load`]. A folder
    /// that does not exist is created.
    ///
    /// # Errors
    ///
    /// Fails when the pattern is not valid, or when the system refuses to read a folder.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let migrations = Folder::new(Path::migrations("")).get_files_by_pattern("*.rs").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_files_by_pattern(&self, pattern: &str) -> Result<Vec<File>, CommonError> {
        let matcher = matcher(pattern)?;
        let tree = Self::new(&self.path).load().await?;

        Ok(tree
            .all_files()
            .into_iter()
            .filter(|file| self.matches(&matcher, &file.path))
            .collect())
    }

    /// The same as [`Folder::get_files_by_pattern`], but it blocks the thread until it
    /// ends.
    ///
    /// # Errors
    ///
    /// Fails when the pattern is not valid, or when the system refuses to read a folder.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let sources = Folder::new("src").get_files_by_pattern_sync("**/*.rs").unwrap();
    ///
    /// assert!(sources.iter().any(|file| file.base == "lib.rs"));
    /// ```
    pub fn get_files_by_pattern_sync(&self, pattern: &str) -> Result<Vec<File>, CommonError> {
        let matcher = matcher(pattern)?;
        let tree = Self::new(&self.path).load_sync()?;

        Ok(tree
            .all_files()
            .into_iter()
            .filter(|file| self.matches(&matcher, &file.path))
            .collect())
    }

    /// The folders inside the folder, and inside its folders, whose path from this
    /// folder matches a pattern, such as `**/models`. Use `**` for all of them.
    ///
    /// A folder that does not exist is created.
    ///
    /// # Errors
    ///
    /// Fails when the pattern is not valid, or when the system refuses to read a folder.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let tests = Folder::new("crates").get_folders_by_pattern("*/tests").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_folders_by_pattern(&self, pattern: &str) -> Result<Vec<Folder>, CommonError> {
        let matcher = matcher(pattern)?;
        let tree = Self::new(&self.path).load().await?;

        Ok(tree
            .all_folders()
            .into_iter()
            .filter(|folder| self.matches(&matcher, &folder.path))
            .collect())
    }

    /// The same as [`Folder::get_folders_by_pattern`], but it blocks the thread until it
    /// ends.
    ///
    /// # Errors
    ///
    /// Fails when the pattern is not valid, or when the system refuses to read a folder.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let folders = Folder::new("src").get_folders_by_pattern_sync("**").unwrap();
    ///
    /// assert!(folders.iter().any(|folder| folder.name == "parser"));
    /// ```
    pub fn get_folders_by_pattern_sync(&self, pattern: &str) -> Result<Vec<Folder>, CommonError> {
        let matcher = matcher(pattern)?;
        let tree = Self::new(&self.path).load_sync()?;

        Ok(tree
            .all_folders()
            .into_iter()
            .filter(|folder| self.matches(&matcher, &folder.path))
            .collect())
    }

    fn matches(&self, matcher: &GlobMatcher, path: &StdPath) -> bool {
        path.strip_prefix(&self.path)
            .is_ok_and(|relative| matcher.is_match(relative.to_string_lossy().replace('\\', "/")))
    }

    fn all_files(self) -> Vec<File> {
        let mut files = self.files;

        for folder in self.folders {
            files.extend(folder.all_files());
        }

        files
    }

    fn all_folders(self) -> Vec<Folder> {
        let mut folders = Vec::new();

        for folder in self.folders {
            let inner = folder.clone().all_folders();

            folders.push(folder);
            folders.extend(inner);
        }

        folders
    }

    fn read(&mut self, options: Reading) -> Loading<'_> {
        Box::pin(async move {
            let metadata = tokio::fs::metadata(&self.path)
                .await
                .map_err(|error| CommonError::io(&self.path, &error))?;
            let mut entries = tokio::fs::read_dir(&self.path)
                .await
                .map_err(|error| CommonError::io(&self.path, &error))?;
            let mut size = 0;

            self.read_metadata(&metadata);
            self.files.clear();
            self.folders.clear();

            while let Some(entry) = entries
                .next_entry()
                .await
                .map_err(|error| CommonError::io(&self.path, &error))?
            {
                let path = entry.path();
                // A broken link, or a file removed while the folder is read, is skipped.
                let metadata = match tokio::fs::metadata(&path).await {
                    Ok(metadata) => metadata,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(CommonError::io(&path, &error)),
                };
                let link = entry.file_type().await.is_ok_and(|kind| kind.is_symlink());

                // A link to a folder is not followed, so a loop of links cannot hang it.
                if metadata.is_dir() && !link {
                    if options.sub {
                        let mut folder = Self::new(&path);

                        size += folder.read(options).await?;
                        self.folders.push(folder);
                    }
                } else if metadata.is_file() {
                    match file(&path, options).await {
                        Ok(file) => self.files.push(file),
                        Err(error) if gone(&error) => continue,
                        Err(error) => return Err(error),
                    }

                    // A link is listed, but its size is of another place.
                    if !link {
                        size += metadata.len();
                    }
                }
            }

            self.folder_size = Some(Parser::size_to_byte(size));
            sort(&mut self.files, &mut self.folders);
            Ok(size)
        })
    }

    fn read_sync(&mut self, options: Reading) -> Result<u64, CommonError> {
        let metadata =
            std::fs::metadata(&self.path).map_err(|error| CommonError::io(&self.path, &error))?;
        let entries =
            std::fs::read_dir(&self.path).map_err(|error| CommonError::io(&self.path, &error))?;
        let mut size = 0;

        self.read_metadata(&metadata);
        self.files.clear();
        self.folders.clear();

        for entry in entries {
            let entry = entry.map_err(|error| CommonError::io(&self.path, &error))?;
            let path = entry.path();
            let metadata = match std::fs::metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(CommonError::io(&path, &error)),
            };
            let link = entry.file_type().is_ok_and(|kind| kind.is_symlink());

            if metadata.is_dir() && !link {
                if options.sub {
                    let mut folder = Self::new(&path);

                    size += folder.read_sync(options)?;
                    self.folders.push(folder);
                }
            } else if metadata.is_file() {
                match file(&path, options).sync() {
                    Ok(file) => self.files.push(file),
                    Err(error) if gone(&error) => continue,
                    Err(error) => return Err(error),
                }

                if !link {
                    size += metadata.len();
                }
            }
        }

        self.folder_size = Some(Parser::size_to_byte(size));
        sort(&mut self.files, &mut self.folders);
        Ok(size)
    }

    fn read_metadata(&mut self, metadata: &std::fs::Metadata) {
        self.created_at = metadata.created().ok();
        self.accessed_at = metadata.accessed().ok();
        self.modified_at = metadata.modified().ok();
    }

    fn ensure_exists(&self) -> Result<(), CommonError> {
        match self.folder_exists || self.path.is_dir() {
            true => Ok(()),
            false => Err(CommonError::NotFoundFolder(self.path.display().to_string())),
        }
    }

    /// A folder copied or moved inside itself would never end.
    fn ensure_outside(&self, target: &StdPath) -> Result<(), CommonError> {
        match target.starts_with(&self.path) {
            true => Err(CommonError::Io {
                path: target.display().to_string(),
                kind: std::io::ErrorKind::InvalidInput,
                reason: "a folder cannot be copied or moved inside itself".to_string(),
            }),
            false => Ok(()),
        }
    }

    fn forget(&mut self) {
        self.files.clear();
        self.folders.clear();
        self.created_at = None;
        self.accessed_at = None;
        self.modified_at = None;
        self.folder_size = None;
        self.folder_exists = false;
        self.original_folder_exists = false;
    }
}

/// Whether the error is of a file that was removed while the folder was read.
fn gone(error: &CommonError) -> bool {
    matches!(
        error,
        CommonError::NotFoundFile(_)
            | CommonError::Io {
                kind: std::io::ErrorKind::NotFound,
                ..
            }
    )
}

/// The same order on every system: by name.
fn sort(files: &mut [File], folders: &mut [Folder]) {
    files.sort_by(|first, second| first.base.cmp(&second.base));
    folders.sort_by(|first, second| first.name.cmp(&second.name));
}

fn matcher(pattern: &str) -> Result<GlobMatcher, CommonError> {
    let glob = globset::GlobBuilder::new(pattern)
        .literal_separator(true)
        .build()
        .map_err(|_| CommonError::InvalidPattern(pattern.to_string()))?;

    Ok(glob.compile_matcher())
}

/// Copy the files of a folder and of its folders. A link to a folder is not followed.
fn copy_tree(
    from: PathBuf,
    to: PathBuf,
) -> Pin<Box<dyn Future<Output = Result<(), CommonError>> + Send>> {
    Box::pin(async move {
        tokio::fs::create_dir_all(&to)
            .await
            .map_err(|error| CommonError::io(&to, &error))?;

        let mut entries = tokio::fs::read_dir(&from)
            .await
            .map_err(|error| CommonError::io(&from, &error))?;

        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|error| CommonError::io(&from, &error))?
        {
            let source = entry.path();
            let target = to.join(entry.file_name());
            let kind = entry
                .file_type()
                .await
                .map_err(|error| CommonError::io(&source, &error))?;

            if kind.is_dir() {
                copy_tree(source, target).await?;
            } else if tokio::fs::metadata(&source)
                .await
                .is_ok_and(|metadata| metadata.is_file())
            {
                tokio::fs::copy(&source, &target)
                    .await
                    .map_err(|error| CommonError::io(&target, &error))?;
            }
        }

        Ok(())
    })
}

fn copy_tree_sync(from: &StdPath, to: &StdPath) -> Result<(), CommonError> {
    std::fs::create_dir_all(to).map_err(|error| CommonError::io(to, &error))?;

    for entry in std::fs::read_dir(from).map_err(|error| CommonError::io(from, &error))? {
        let entry = entry.map_err(|error| CommonError::io(from, &error))?;
        let source = entry.path();
        let target = to.join(entry.file_name());
        let kind = entry
            .file_type()
            .map_err(|error| CommonError::io(&source, &error))?;

        if kind.is_dir() {
            copy_tree_sync(&source, &target)?;
        } else if source.is_file() {
            std::fs::copy(&source, &target).map_err(|error| CommonError::io(&target, &error))?;
        }
    }

    Ok(())
}

/// The load of a file inside the folder, with its content only when the folder reads it.
fn file(path: &StdPath, reading: Reading) -> FileLoad {
    let load = File::new(path).load();

    if reading.content {
        load
    } else {
        load.without_content()
    }
}

/// The reading of a [`Folder`], made by [`Folder::load`]. It runs with `.await`, or with
/// [`FolderLoad::sync`] without it.
#[derive(Debug)]
#[must_use = "a load does nothing until it is awaited or run with `sync()`"]
pub struct FolderLoad {
    /// The folder to read.
    folder: Folder,
    /// What is read.
    reading: Reading,
}

impl FolderLoad {
    /// Read only the files of the folder, without the folders inside it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let src = Folder::new("src").load().without_sub().sync().unwrap();
    ///
    /// assert!(src.folders.is_empty());
    /// ```
    pub fn without_sub(mut self) -> Self {
        self.reading.sub = false;
        self
    }

    /// Read the content of each file too.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let src = Folder::new("src").load().with_content().sync().unwrap();
    ///
    /// assert!(src.files.iter().all(|file| file.content.is_some()));
    /// ```
    pub fn with_content(mut self) -> Self {
        self.reading.content = true;
        self
    }

    /// Run the load without `.await`, blocking the thread until it ends.
    ///
    /// # Errors
    ///
    /// The same errors of [`Folder::load`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let src = Folder::new("src").load().without_sub().with_content().sync().unwrap();
    ///
    /// assert!(src.folder_exists);
    /// ```
    pub fn sync(self) -> Result<Folder, CommonError> {
        self.folder.load_with_sync(self.reading)
    }
}

impl IntoFuture for FolderLoad {
    type Output = Result<Folder, CommonError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.folder.load_with(self.reading))
    }
}
