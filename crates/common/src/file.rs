use std::future::{Future, IntoFuture};
use std::path::{Path as StdPath, PathBuf};
use std::pin::Pin;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Serialize, Serializer};
use tokio::io::AsyncWriteExt;

use crate::{CommonError, ObjectBuilder, Parser, Path, Str};

/// A file of the disk, with its name, its dates and, when it was read, its content.
///
/// Creating it touches nothing: [`File::load`] reads the file, or writes it when it was
/// created with [`File::with_content`] and does not exist yet. Most methods that touch
/// the disk have a `_sync` twin for code that is not async.
///
/// A relative path starts in the folder where the program runs.
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
///
/// # async fn run() -> Result<()> {
/// let file = File::with_content(Path::storage("reports/day.txt"), "sales: 10").load().await?;
///
/// assert_eq!(file.base, "day.txt");
/// assert_eq!(file.get_content_as_string().await?, "sales: 10");
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    /// The folder of the file.
    pub dir: PathBuf,
    /// The name without the extension, such as `day`.
    pub name: String,
    /// The name with the extension, such as `day.txt`.
    pub base: String,
    /// The whole path.
    pub path: PathBuf,
    /// The path as a `file://` address.
    pub href: String,
    /// The MIME type by the extension, such as `text/plain`, when it is known.
    pub mime: Option<String>,
    /// The extension with its dot, such as `.txt`, or empty.
    pub extension: String,
    /// When it was created. Some systems do not tell it.
    #[serde(serialize_with = "iso")]
    pub created_at: Option<SystemTime>,
    /// When it was last read.
    #[serde(serialize_with = "iso")]
    pub accessed_at: Option<SystemTime>,
    /// When it was last changed.
    #[serde(serialize_with = "iso")]
    pub modified_at: Option<SystemTime>,
    /// The size, such as `1.5KB`, after it is loaded.
    pub file_size: Option<String>,
    /// Whether the file exists.
    pub file_exists: bool,
    /// Whether it was made by [`File::copy`].
    pub is_copy: bool,
    /// The folder it was created with.
    pub original_dir: PathBuf,
    /// The name it was created with, before [`File::mocked_values`].
    pub original_name: String,
    /// The name with the extension it was created with.
    pub original_base: String,
    /// The path it was created with.
    pub original_path: PathBuf,
    /// The `file://` address it was created with.
    pub original_href: String,
    /// Whether the original path existed when it was created.
    pub original_file_exists: bool,
    /// The content, when it was read or given. It is not written in JSON.
    #[serde(skip)]
    pub content: Option<Vec<u8>>,
}

impl File {
    /// A file in this path. Nothing is read yet.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let file = File::new("/app/storage/day.txt");
    ///
    /// assert_eq!((file.name.as_str(), file.extension.as_str()), ("day", ".txt"));
    /// assert_eq!(file.mime.as_deref(), Some("text/plain"));
    /// ```
    pub fn new(path: impl AsRef<StdPath>) -> Self {
        let path = absolute(path.as_ref());
        let dir = path.parent().map(StdPath::to_path_buf).unwrap_or_default();
        let base = path
            .file_name()
            .map(|base| base.to_string_lossy().into_owned())
            .unwrap_or_default();
        let extension = path
            .extension()
            .map(|extension| format!(".{}", extension.to_string_lossy()))
            .unwrap_or_default();
        let name = base.strip_suffix(&extension).unwrap_or(&base).to_string();
        let exists = path.is_file();

        Self {
            mime: Parser::path_to_mime(&base).map(str::to_string),
            href: href(&path),
            original_href: href(&path),
            original_dir: dir.clone(),
            original_name: name.clone(),
            original_base: base.clone(),
            original_path: path.clone(),
            original_file_exists: exists,
            dir,
            name,
            base,
            path,
            extension,
            created_at: None,
            accessed_at: None,
            modified_at: None,
            file_size: None,
            file_exists: exists,
            is_copy: false,
            content: None,
        }
    }

    /// A file that [`File::load`] creates with this content when it does not exist.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let file = File::with_content(Path::storage("hello.txt"), "Hello!").load().await?;
    ///
    /// assert!(file.file_exists);
    /// # Ok(())
    /// # }
    /// ```
    pub fn with_content(path: impl AsRef<StdPath>, content: impl Into<Vec<u8>>) -> Self {
        let mut file = Self::new(path);

        file.content = Some(content.into());
        file
    }

    /// Give the file a random name with the same extension, when it does not exist yet.
    /// It helps to save uploads without trusting the name sent by the user.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let file = File::with_content("/app/uploads/photo.png", "...").mocked_values();
    ///
    /// assert_ne!(file.name, "photo");
    /// assert_eq!(file.extension, ".png");
    /// ```
    #[must_use]
    pub fn mocked_values(mut self) -> Self {
        if self.original_file_exists {
            return self;
        }

        self.name = Str::random(39);
        self.base = format!("{}{}", self.name, self.extension);
        self.path = self.dir.join(&self.base);
        self.href = href(&self.path);
        self
    }

    /// Convert to JSON, with the keys in camel case and the dates as ISO texts in UTC, such
    /// as `2024-01-31T12:00:00.000Z`. The content is left out, because it can be big.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let json = File::new("/app/storage/day.txt").to_json();
    ///
    /// assert_eq!(json["base"], "day.txt");
    /// assert_eq!(json["fileExists"], false);
    /// ```
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// Whether a file exists in this path. A folder is not a file.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() {
    /// assert!(File::exists("Cargo.toml").await);
    /// # }
    /// ```
    pub async fn exists(path: impl AsRef<StdPath>) -> bool {
        tokio::fs::metadata(absolute(path.as_ref()))
            .await
            .is_ok_and(|metadata| metadata.is_file())
    }

    /// The same as [`File::exists`], but it blocks the thread until it ends.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(File::exists_sync("Cargo.toml"));
    /// ```
    pub fn exists_sync(path: impl AsRef<StdPath>) -> bool {
        absolute(path.as_ref()).is_file()
    }

    /// Whether the path is a file.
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
    /// assert!(!File::is_file("src").await?);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn is_file(path: impl AsRef<StdPath>) -> Result<bool, CommonError> {
        let path = absolute(path.as_ref());
        let metadata = tokio::fs::metadata(&path)
            .await
            .map_err(|error| CommonError::io(&path, &error))?;

        Ok(metadata.is_file())
    }

    /// The same as [`File::is_file`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when nothing exists in the path.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(File::is_file_sync("Cargo.toml").unwrap());
    /// ```
    pub fn is_file_sync(path: impl AsRef<StdPath>) -> Result<bool, CommonError> {
        let path = absolute(path.as_ref());
        let metadata = std::fs::metadata(&path).map_err(|error| CommonError::io(&path, &error))?;

        Ok(metadata.is_file())
    }

    /// Remove a file when it exists. A file that does not exist is not an error.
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
    /// File::safe_remove(Path::storage("old.txt")).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn safe_remove(path: impl AsRef<StdPath>) -> Result<(), CommonError> {
        let path = absolute(path.as_ref());

        match tokio::fs::remove_file(&path).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(CommonError::io(&path, &error))
            }
            _ => Ok(()),
        }
    }

    /// Create a file with this amount of bytes, and its folders. It helps to test limits
    /// of uploads.
    ///
    /// # Errors
    ///
    /// Fails when the system refuses to create it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// File::create_file_of_size(Path::vm_tmp("big.txt"), 1024).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn create_file_of_size(
        path: impl AsRef<StdPath>,
        size: u64,
    ) -> Result<(), CommonError> {
        let path = absolute(path.as_ref());

        create_parent(&path).await?;

        let file = tokio::fs::File::create(&path)
            .await
            .map_err(|error| CommonError::io(&path, &error))?;

        file.set_len(size)
            .await
            .map_err(|error| CommonError::io(&path, &error))
    }

    /// Read the information and the content of the file. When the file does not exist
    /// and it has a content, it is created first, with its folders.
    ///
    /// It runs with `.await`. Its option comes after it, as in
    /// `load().without_content()`, and [`FileLoad::sync`] runs it without `.await`.
    ///
    /// # Errors
    ///
    /// Fails with [`CommonError::NotFoundFile`] when the file does not exist and has no
    /// content, or when the system refuses to read or write it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let file = File::new("Cargo.toml").load().await?;
    /// let video = File::new("video.mp4").load().without_content().await?;
    ///
    /// println!("{:?}", video.file_size);
    /// # Ok(())
    /// # }
    /// ```
    pub fn load(self) -> FileLoad {
        FileLoad {
            file: self,
            with_content: true,
        }
    }

    /// The same as [`File::load`], but it blocks the thread until it ends. With an option,
    /// write `load()`, the option and then [`FileLoad::sync`].
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist and has no content, or when the system
    /// refuses to read or write it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let file = File::new("Cargo.toml").load_sync().unwrap();
    ///
    /// assert!(file.content.is_some());
    /// ```
    pub fn load_sync(self) -> Result<Self, CommonError> {
        self.load().sync()
    }

    /// Read the file, with its content when `with_content` is true.
    async fn read(mut self, with_content: bool) -> Result<Self, CommonError> {
        // The content given is what the file has only when it was just written.
        let mut written = false;

        if !self.file_exists {
            let Some(content) = &self.content else {
                return Err(CommonError::NotFoundFile(self.path.display().to_string()));
            };

            create_parent(&self.path).await?;
            tokio::fs::write(&self.path, content)
                .await
                .map_err(|error| CommonError::io(&self.path, &error))?;
            self.file_exists = true;
            written = true;
        }

        let metadata = tokio::fs::metadata(&self.path)
            .await
            .map_err(|error| CommonError::io(&self.path, &error))?;

        self.read_metadata(&metadata);

        match with_content {
            true if !written => {
                self.content = Some(
                    tokio::fs::read(&self.path)
                        .await
                        .map_err(|error| CommonError::io(&self.path, &error))?,
                );
            }
            true => {}
            false => self.content = None,
        }

        Ok(self)
    }

    /// The same as [`File::read`], blocking the thread.
    fn read_sync(mut self, with_content: bool) -> Result<Self, CommonError> {
        let mut written = false;

        if !self.file_exists {
            let Some(content) = &self.content else {
                return Err(CommonError::NotFoundFile(self.path.display().to_string()));
            };

            create_parent_sync(&self.path)?;
            std::fs::write(&self.path, content)
                .map_err(|error| CommonError::io(&self.path, &error))?;
            self.file_exists = true;
            written = true;
        }

        let metadata =
            std::fs::metadata(&self.path).map_err(|error| CommonError::io(&self.path, &error))?;

        self.read_metadata(&metadata);

        match with_content {
            true if !written => {
                self.content = Some(
                    std::fs::read(&self.path)
                        .map_err(|error| CommonError::io(&self.path, &error))?,
                );
            }
            true => {}
            false => self.content = None,
        }

        Ok(self)
    }

    /// Remove the file from the disk.
    ///
    /// # Errors
    ///
    /// Fails with [`CommonError::NotFoundFile`] when it does not exist, or when the
    /// system refuses to remove it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let mut file = File::new(Path::storage("old.txt"));
    ///
    /// file.remove().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn remove(&mut self) -> Result<(), CommonError> {
        self.ensure_exists()?;
        tokio::fs::remove_file(&self.path)
            .await
            .map_err(|error| CommonError::io(&self.path, &error))?;
        self.forget();

        Ok(())
    }

    /// The same as [`File::remove`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, or when the system refuses to remove it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// File::new(Path::storage("old.txt")).remove_sync().unwrap();
    /// ```
    pub fn remove_sync(&mut self) -> Result<(), CommonError> {
        self.ensure_exists()?;
        std::fs::remove_file(&self.path).map_err(|error| CommonError::io(&self.path, &error))?;
        self.forget();

        Ok(())
    }

    /// Copy the file to another path, creating its folders. A file already in that path
    /// is replaced. The copy is loaded without the content, so a big file never goes to
    /// memory.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, when the path is its own, or when the system
    /// refuses to copy it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let copy = File::new("Cargo.toml").copy(Path::vm_tmp("Cargo.toml")).await?;
    ///
    /// assert!(copy.is_copy);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn copy(&self, path: impl AsRef<StdPath>) -> Result<Self, CommonError> {
        let target = absolute(path.as_ref());

        self.ensure_exists()?;
        self.ensure_other(&target)?;
        create_parent(&target).await?;
        tokio::fs::copy(&self.path, &target)
            .await
            .map_err(|error| CommonError::io(&target, &error))?;

        let mut copy = Self::new(&target).load().without_content().await?;

        copy.is_copy = true;
        Ok(copy)
    }

    /// The same as [`File::copy`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, or when the system refuses to copy it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// let copy = File::new("Cargo.toml").copy_sync(Path::vm_tmp("Cargo.toml")).unwrap();
    /// ```
    pub fn copy_sync(&self, path: impl AsRef<StdPath>) -> Result<Self, CommonError> {
        let target = absolute(path.as_ref());

        self.ensure_exists()?;
        self.ensure_other(&target)?;
        create_parent_sync(&target)?;
        std::fs::copy(&self.path, &target).map_err(|error| CommonError::io(&target, &error))?;

        let mut copy = Self::new(&target).load().without_content().sync()?;

        copy.is_copy = true;
        Ok(copy)
    }

    /// Move the file to another path, creating its folders. A file already in that path
    /// is replaced. It is not called `move`, because Rust keeps that word for itself.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, or when the system refuses to move it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let file = File::new(Path::vm_tmp("upload.tmp")).move_to(Path::storage("avatar.png")).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn move_to(self, path: impl AsRef<StdPath>) -> Result<Self, CommonError> {
        let target = absolute(path.as_ref());

        self.ensure_exists()?;
        create_parent(&target).await?;

        // Another disk cannot rename, so the file is copied and removed. Any other
        // failure is returned as it is.
        if let Err(error) = tokio::fs::rename(&self.path, &target).await {
            if error.kind() != std::io::ErrorKind::CrossesDevices {
                return Err(CommonError::io(&target, &error));
            }

            tokio::fs::copy(&self.path, &target)
                .await
                .map_err(|error| CommonError::io(&target, &error))?;
            tokio::fs::remove_file(&self.path)
                .await
                .map_err(|error| CommonError::io(&self.path, &error))?;
        }

        Self::new(&target).load().without_content().await
    }

    /// The same as [`File::move_to`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, or when the system refuses to move it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// let file = File::new(Path::vm_tmp("upload.tmp")).move_to_sync(Path::storage("avatar.png")).unwrap();
    /// ```
    pub fn move_to_sync(self, path: impl AsRef<StdPath>) -> Result<Self, CommonError> {
        let target = absolute(path.as_ref());

        self.ensure_exists()?;
        create_parent_sync(&target)?;

        if let Err(error) = std::fs::rename(&self.path, &target) {
            if error.kind() != std::io::ErrorKind::CrossesDevices {
                return Err(CommonError::io(&target, &error));
            }

            std::fs::copy(&self.path, &target).map_err(|error| CommonError::io(&target, &error))?;
            std::fs::remove_file(&self.path)
                .map_err(|error| CommonError::io(&self.path, &error))?;
        }

        Self::new(&target).load().without_content().sync()
    }

    /// Add data at the end of the file.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, or when the system refuses to write it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// File::new(Path::logs("app.log")).append("a new line\n").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn append(&mut self, data: impl AsRef<[u8]>) -> Result<(), CommonError> {
        self.ensure_exists()?;

        let mut file = tokio::fs::OpenOptions::new()
            .append(true)
            .open(&self.path)
            .await
            .map_err(|error| CommonError::io(&self.path, &error))?;

        file.write_all(data.as_ref())
            .await
            .map_err(|error| CommonError::io(&self.path, &error))?;
        self.after_write(data.as_ref(), false);

        Ok(())
    }

    /// The same as [`File::append`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, or when the system refuses to write it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// File::new(Path::logs("app.log")).append_sync("a new line\n").unwrap();
    /// ```
    pub fn append_sync(&mut self, data: impl AsRef<[u8]>) -> Result<(), CommonError> {
        use std::io::Write;

        self.ensure_exists()?;

        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&self.path)
            .map_err(|error| CommonError::io(&self.path, &error))?;

        file.write_all(data.as_ref())
            .map_err(|error| CommonError::io(&self.path, &error))?;
        self.after_write(data.as_ref(), false);

        Ok(())
    }

    /// Add data at the start of the file.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, or when the system refuses to read or write
    /// it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// File::new(Path::storage("list.csv")).prepend("id,name\n").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn prepend(&mut self, data: impl AsRef<[u8]>) -> Result<(), CommonError> {
        self.ensure_exists()?;

        let current = tokio::fs::read(&self.path)
            .await
            .map_err(|error| CommonError::io(&self.path, &error))?;

        tokio::fs::write(&self.path, [data.as_ref(), &current].concat())
            .await
            .map_err(|error| CommonError::io(&self.path, &error))?;
        self.after_write(data.as_ref(), true);

        Ok(())
    }

    /// The same as [`File::prepend`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, or when the system refuses to read or write
    /// it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// File::new(Path::storage("list.csv")).prepend_sync("id,name\n").unwrap();
    /// ```
    pub fn prepend_sync(&mut self, data: impl AsRef<[u8]>) -> Result<(), CommonError> {
        self.ensure_exists()?;

        let current =
            std::fs::read(&self.path).map_err(|error| CommonError::io(&self.path, &error))?;

        std::fs::write(&self.path, [data.as_ref(), &current].concat())
            .map_err(|error| CommonError::io(&self.path, &error))?;
        self.after_write(data.as_ref(), true);

        Ok(())
    }

    /// Replace the whole content of the file, creating it and its folders when needed.
    ///
    /// # Errors
    ///
    /// Fails when the system refuses to write it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// File::new(Path::storage("hello.txt")).set_content("Hello!").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn set_content(&mut self, content: impl AsRef<[u8]>) -> Result<(), CommonError> {
        create_parent(&self.path).await?;
        tokio::fs::write(&self.path, content.as_ref())
            .await
            .map_err(|error| CommonError::io(&self.path, &error))?;
        self.after_replace(content.as_ref());

        Ok(())
    }

    /// The same as [`File::set_content`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the system refuses to write it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// File::new(Path::storage("hello.txt")).set_content_sync("Hello!").unwrap();
    /// ```
    pub fn set_content_sync(&mut self, content: impl AsRef<[u8]>) -> Result<(), CommonError> {
        create_parent_sync(&self.path)?;
        std::fs::write(&self.path, content.as_ref())
            .map_err(|error| CommonError::io(&self.path, &error))?;
        self.after_replace(content.as_ref());

        Ok(())
    }

    /// The content of the file. It is read from the disk unless it is already loaded.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, or when the system refuses to read it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let bytes = File::new("logo.png").get_content().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_content(&self) -> Result<Vec<u8>, CommonError> {
        if let Some(content) = &self.content {
            return Ok(content.clone());
        }

        self.ensure_exists()?;
        tokio::fs::read(&self.path)
            .await
            .map_err(|error| CommonError::io(&self.path, &error))
    }

    /// The same as [`File::get_content`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, or when the system refuses to read it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(!File::new("Cargo.toml").get_content_sync().unwrap().is_empty());
    /// ```
    pub fn get_content_sync(&self) -> Result<Vec<u8>, CommonError> {
        if let Some(content) = &self.content {
            return Ok(content.clone());
        }

        self.ensure_exists()?;
        std::fs::read(&self.path).map_err(|error| CommonError::io(&self.path, &error))
    }

    /// The content of the file as a text.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read, or when it is not UTF-8 text.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let readme = File::new("README.md").get_content_as_string().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_content_as_string(&self) -> Result<String, CommonError> {
        utf8(self.get_content().await?)
    }

    /// The same as [`File::get_content_as_string`], but it blocks the thread until it
    /// ends.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read, or when it is not UTF-8 text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(File::new("Cargo.toml").get_content_as_string_sync().unwrap().contains("[package]"));
    /// ```
    pub fn get_content_as_string_sync(&self) -> Result<String, CommonError> {
        utf8(self.get_content_sync()?)
    }

    /// The content of the file read as JSON, into any type.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read, or when it is not the expected JSON.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let package: Value = File::new("package.json").get_content_as_json().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_content_as_json<T: DeserializeOwned>(&self) -> Result<T, CommonError> {
        json(&self.get_content().await?)
    }

    /// The same as [`File::get_content_as_json`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read, or when it is not the expected JSON.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// let package: Value = File::new("package.json").get_content_as_json_sync().unwrap();
    /// ```
    pub fn get_content_as_json_sync<T: DeserializeOwned>(&self) -> Result<T, CommonError> {
        json(&self.get_content_sync()?)
    }

    /// The content of the file read as YAML, into any type. Needs the `yaml` feature.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read, or when it is not the expected YAML.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let compose: Value = File::new("docker-compose.yml").get_content_as_yaml().await?;
    /// # Ok(())
    /// # }
    /// ```
    #[cfg(feature = "yaml")]
    pub async fn get_content_as_yaml<T: DeserializeOwned>(&self) -> Result<T, CommonError> {
        Parser::yaml_string_to_object(&self.get_content_as_string().await?)
    }

    /// The same as [`File::get_content_as_yaml`], but it blocks the thread until it ends.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read, or when it is not the expected YAML.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// let compose: Value = File::new("docker-compose.yml").get_content_as_yaml_sync().unwrap();
    /// ```
    #[cfg(feature = "yaml")]
    pub fn get_content_as_yaml_sync<T: DeserializeOwned>(&self) -> Result<T, CommonError> {
        Parser::yaml_string_to_object(&self.get_content_as_string_sync()?)
    }

    /// The JSON of the file in an [`ObjectBuilder`].
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read, or when it is not JSON.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let package = File::new("package.json").get_content_as_builder().await?;
    ///
    /// println!("{:?}", package.get("scripts.test"));
    /// # Ok(())
    /// # }
    /// ```
    pub async fn get_content_as_builder(&self) -> Result<ObjectBuilder, CommonError> {
        Ok(ObjectBuilder::from(
            self.get_content_as_json::<serde_json::Value>().await?,
        ))
    }

    /// The same as [`File::get_content_as_builder`], but it blocks the thread until it
    /// ends.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read, or when it is not JSON.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// let package = File::new("package.json").get_content_as_builder_sync().unwrap();
    /// ```
    pub fn get_content_as_builder_sync(&self) -> Result<ObjectBuilder, CommonError> {
        Ok(ObjectBuilder::from(
            self.get_content_as_json_sync::<serde_json::Value>()?,
        ))
    }

    /// Open the file to read it in parts, without the whole content in memory. Read it
    /// with the methods of the prelude, such as `read_to_end`, or send it to another
    /// stream.
    ///
    /// # Errors
    ///
    /// Fails when the file does not exist, or when the system refuses to open it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let mut stream = File::new("video.mp4").create_read_stream().await?;
    /// let mut start = [0; 1024];
    ///
    /// stream.read_exact(&mut start).await.ok();
    /// # Ok(())
    /// # }
    /// ```
    pub async fn create_read_stream(&self) -> Result<tokio::fs::File, CommonError> {
        tokio::fs::File::open(&self.path)
            .await
            .map_err(|error| CommonError::io(&self.path, &error))
    }

    /// Open the file to write it in parts, creating it and its folders. What it had
    /// before is replaced.
    ///
    /// # Errors
    ///
    /// Fails when the system refuses to create it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # async fn run() -> Result<()> {
    /// let mut stream = File::new(Path::storage("export.csv")).create_write_stream().await?;
    ///
    /// stream.write_all(b"id,name\n").await.ok();
    /// # Ok(())
    /// # }
    /// ```
    pub async fn create_write_stream(&self) -> Result<tokio::fs::File, CommonError> {
        create_parent(&self.path).await?;
        tokio::fs::File::create(&self.path)
            .await
            .map_err(|error| CommonError::io(&self.path, &error))
    }

    fn ensure_exists(&self) -> Result<(), CommonError> {
        match self.file_exists || self.path.is_file() {
            true => Ok(()),
            false => Err(CommonError::NotFoundFile(self.path.display().to_string())),
        }
    }

    /// Copying a file onto itself would empty it.
    fn ensure_other(&self, target: &StdPath) -> Result<(), CommonError> {
        match target == self.path {
            true => Err(CommonError::Io {
                path: target.display().to_string(),
                kind: std::io::ErrorKind::InvalidInput,
                reason: "a file cannot be copied onto itself".to_string(),
            }),
            false => Ok(()),
        }
    }

    fn read_metadata(&mut self, metadata: &std::fs::Metadata) {
        self.created_at = metadata.created().ok();
        self.accessed_at = metadata.accessed().ok();
        self.modified_at = metadata.modified().ok();
        self.file_size = Some(Parser::size_to_byte(metadata.len()));
    }

    fn forget(&mut self) {
        self.content = None;
        self.created_at = None;
        self.accessed_at = None;
        self.modified_at = None;
        self.file_size = None;
        self.file_exists = false;
        self.original_file_exists = false;
    }

    /// Keep the loaded content the same as the disk after adding data.
    fn after_write(&mut self, data: &[u8], at_start: bool) {
        if let Some(content) = &mut self.content {
            match at_start {
                true => content.splice(0..0, data.iter().copied()).for_each(drop),
                false => content.extend_from_slice(data),
            }
        }

        self.file_exists = true;
    }

    fn after_replace(&mut self, content: &[u8]) {
        if self.content.is_some() {
            self.content = Some(content.to_vec());
        }

        self.file_exists = true;
    }
}

/// A path that starts in the folder where the program runs when it is relative.
pub(crate) fn absolute(path: &StdPath) -> PathBuf {
    match path.is_absolute() {
        true => crate::path::normalize(path),
        false => Path::pwd(path),
    }
}

pub(crate) async fn create_parent(path: &StdPath) -> Result<(), CommonError> {
    match path.parent() {
        Some(parent) => tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| CommonError::io(parent, &error)),
        None => Ok(()),
    }
}

pub(crate) fn create_parent_sync(path: &StdPath) -> Result<(), CommonError> {
    match path.parent() {
        Some(parent) => {
            std::fs::create_dir_all(parent).map_err(|error| CommonError::io(parent, &error))
        }
        None => Ok(()),
    }
}

/// The `file://` address of a path.
fn href(path: &StdPath) -> String {
    const PATH: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
        .add(b' ')
        .add(b'"')
        .add(b'#')
        .add(b'%')
        .add(b'<')
        .add(b'>')
        .add(b'?')
        .add(b'`')
        .add(b'{')
        .add(b'}');
    let text = path.to_string_lossy().replace('\\', "/");
    let text = if text.starts_with('/') {
        text
    } else {
        format!("/{text}")
    };

    format!(
        "file://{}",
        percent_encoding::utf8_percent_encode(&text, PATH)
    )
}

fn utf8(bytes: Vec<u8>) -> Result<String, CommonError> {
    String::from_utf8(bytes).map_err(|error| CommonError::InvalidData {
        format: "UTF-8",
        reason: error.to_string(),
    })
}

fn json<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, CommonError> {
    serde_json::from_slice(bytes).map_err(|error| CommonError::InvalidData {
        format: "JSON",
        reason: error.to_string(),
    })
}

/// A date as an ISO text in UTC, with milliseconds: `2024-01-31T12:00:00.000Z`.
pub(crate) fn iso<S: Serializer>(
    time: &Option<SystemTime>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match time {
        Some(time) => serializer.serialize_str(&iso_text(*time)),
        None => serializer.serialize_none(),
    }
}

/// The days since 1970 as a year, a month and a day, by the algorithm of Howard Hinnant.
#[doc(hidden)]
pub fn iso_text(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs();
    let days = (seconds / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let rest = seconds % 86_400;

    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60,
        since.subsec_millis()
    )
}

/// The reading of a [`File`], made by [`File::load`]. It runs with `.await`, or with
/// [`FileLoad::sync`] without it.
#[derive(Debug)]
#[must_use = "a load does nothing until it is awaited or run with `sync()`"]
pub struct FileLoad {
    /// The file to read.
    file: File,
    /// Whether the content is read too.
    with_content: bool,
}

impl FileLoad {
    /// Read only the information of the file, without its content, for a big file, such as
    /// a video.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let file = File::new("Cargo.toml").load().without_content().sync().unwrap();
    ///
    /// assert_eq!(file.content, None);
    /// assert!(file.file_size.is_some());
    /// ```
    pub fn without_content(mut self) -> Self {
        self.with_content = false;
        self
    }

    /// Run the load without `.await`, blocking the thread until it ends.
    ///
    /// # Errors
    ///
    /// The same errors of [`File::load`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let file = File::new("Cargo.toml").load().without_content().sync().unwrap();
    ///
    /// assert!(file.file_exists);
    /// ```
    pub fn sync(self) -> Result<File, CommonError> {
        self.file.read_sync(self.with_content)
    }
}

impl IntoFuture for FileLoad {
    type Output = Result<File, CommonError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.file.read(self.with_content))
    }
}
