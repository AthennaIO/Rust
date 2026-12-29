use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

use athenna_common::Url;

use crate::{
    DiskConfig, Driver, FileStream, ListFile, ListOptions, ListResult, PutOptions, ReadRange,
    SignedUrlOptions, SignedUrlResult, StatResult, StorageError, key,
};

/// A file of a fake disk.
#[derive(Debug, Clone)]
struct FakeFile {
    content: Vec<u8>,
    content_type: Option<String>,
    metadata: BTreeMap<String, String>,
    updated_at: SystemTime,
}

/// The files of the fake disks, by the name of the disk, while the program runs.
static FILES: LazyLock<Mutex<HashMap<String, BTreeMap<String, FakeFile>>>> =
    LazyLock::new(Default::default);

/// The driver `fake`: keeps the files in memory, for the tests.
///
/// Each disk has its own files, kept while the program runs, so a disk made fake in a
/// test with `Config::set()` keeps the files that the code wrote. `delete_all("")` clears
/// them. With `DiskConfig::fake().fail(message)`, every action that would reach the files
/// fails with [`StorageError::Fake`], as when a bucket is down. `url()` and `parse_url()`
/// still work, as in S3, where they never reach the bucket.
///
/// # Examples
///
/// ```
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), athenna_storage::StorageError> {
/// use athenna_config::Config;
/// use athenna_storage::prelude::*;
///
/// Config::set("storage.disks.s3", DiskConfig::fake()).unwrap();
///
/// Storage::disk("s3")?.put("users/1.png", vec![1, 2, 3]).await?;
///
/// assert_eq!(Storage::disk("s3")?.get_buffer("users/1.png").await?, [1, 2, 3]);
///
/// Config::set("storage.disks.s3", DiskConfig::fake().fail("bucket down")).unwrap();
///
/// assert!(Storage::disk("s3")?.put("users/2.png", vec![1]).await.is_err());
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct FakeDriver {
    disk: String,
    url: String,
    fail: Option<String>,
}

impl FakeDriver {
    /// The address of the URLs of a fake disk without `url`.
    pub const DEFAULT_URL: &str = "https://fake.storage";

    /// The fake driver of a disk.
    ///
    /// # Errors
    ///
    /// Never fails. It returns a `Result` to be a maker of
    /// [`DriverFactory::create_driver()`](crate::DriverFactory::create_driver).
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{DiskConfig, Driver, FakeDriver};
    ///
    /// let driver = FakeDriver::new("photos", &DiskConfig::fake()).unwrap();
    ///
    /// assert_eq!(driver.url("a.png").unwrap(), "https://fake.storage/a.png");
    /// ```
    pub fn new(disk: &str, config: &DiskConfig) -> Result<Self, StorageError> {
        Ok(Self {
            disk: disk.into(),
            url: config
                .url
                .clone()
                .unwrap_or_else(|| Self::DEFAULT_URL.into()),
            fail: config.fail.clone(),
        })
    }

    /// Run with the files of the disk, or fail as `fail()` asked.
    fn files<T>(
        &self,
        run: impl FnOnce(&mut BTreeMap<String, FakeFile>) -> Result<T, StorageError>,
    ) -> Result<T, StorageError> {
        if let Some(message) = &self.fail {
            return Err(StorageError::Fake {
                message: message.clone(),
            });
        }

        let mut disks = FILES.lock().unwrap_or_else(PoisonError::into_inner);

        run(disks.entry(self.disk.clone()).or_default())
    }

    fn file(&self, key: &str) -> Result<FakeFile, StorageError> {
        self.files(|files| {
            files
                .get(key)
                .cloned()
                .ok_or_else(|| StorageError::NotFound { key: key.into() })
        })
    }
}

impl Driver for FakeDriver {
    async fn stat(&self, key: &str) -> Result<StatResult, StorageError> {
        let file = self.file(key)?;
        let mut stat = StatResult::new(key, file.content.len() as u64);

        stat.content_type = file.content_type;
        stat.last_modified = Some(file.updated_at);
        stat.metadata = file.metadata;

        Ok(stat)
    }

    async fn get_buffer(
        &self,
        key: &str,
        range: Option<ReadRange>,
    ) -> Result<Vec<u8>, StorageError> {
        self.files(|files| {
            let file = files
                .get(key)
                .ok_or_else(|| StorageError::NotFound { key: key.into() })?;

            Ok(match range {
                Some(range) => range.slice(&file.content).to_vec(),
                None => file.content.clone(),
            })
        })
    }

    async fn get_stream(
        &self,
        key: &str,
        range: Option<ReadRange>,
    ) -> Result<FileStream, StorageError> {
        let content = self.get_buffer(key, range).await?;

        Ok(FileStream::from_bytes(content))
    }

    async fn put(
        &self,
        key: &str,
        content: Vec<u8>,
        options: PutOptions,
    ) -> Result<(), StorageError> {
        let file = FakeFile {
            content_type: Some(options.content_type_of(key)),
            content,
            metadata: options.metadata,
            updated_at: SystemTime::now(),
        };

        self.files(|files| {
            files.insert(key.into(), file);
            Ok(())
        })
    }

    async fn copy(&self, from: &str, to: &str) -> Result<(), StorageError> {
        self.files(|files| {
            let mut file = files
                .get(from)
                .cloned()
                .ok_or_else(|| StorageError::NotFound { key: from.into() })?;

            file.updated_at = SystemTime::now();
            files.insert(to.into(), file);
            Ok(())
        })
    }

    async fn move_to(&self, from: &str, to: &str) -> Result<(), StorageError> {
        self.files(|files| {
            let mut file = files
                .remove(from)
                .ok_or_else(|| StorageError::NotFound { key: from.into() })?;

            file.updated_at = SystemTime::now();
            files.insert(to.into(), file);
            Ok(())
        })
    }

    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        self.files(|files| {
            files.remove(key);
            Ok(())
        })
    }

    async fn delete_all(&self, prefix: &str) -> Result<(), StorageError> {
        self.files(|files| {
            files.retain(|key, _| !key::inside(key, prefix));
            Ok(())
        })
    }

    async fn list(&self, prefix: &str, options: ListOptions) -> Result<ListResult, StorageError> {
        self.files(|files| {
            let cursor = options.cursor.as_deref().unwrap_or_default();
            let found = files
                .iter()
                .filter(|(key, _)| key.as_str() > cursor && key::inside(key, prefix))
                .map(|(key, file)| {
                    let mut item = ListFile::new(key.as_str(), file.content.len() as u64);

                    item.last_modified = Some(file.updated_at);
                    item
                });
            let (files, next_cursor) = super::page(found, |file| &file.key, options.limit);

            Ok(ListResult::new(files, next_cursor))
        })
    }

    fn url(&self, key: &str) -> Result<String, StorageError> {
        Ok(Url::join(&self.url, key))
    }

    fn parse_url(&self, url: &str) -> Option<String> {
        super::parse_url(url, Some(&self.url))
    }

    async fn get_signed_url(
        &self,
        key: &str,
        options: SignedUrlOptions,
    ) -> Result<SignedUrlResult, StorageError> {
        self.files(|_| Ok(()))?;

        let url = format!(
            "{}/{}/{}?expires={}",
            Self::DEFAULT_URL,
            options.method.as_str(),
            Url::encode_path(key),
            options.expires_in.as_secs(),
        );

        Ok(SignedUrlResult::new(
            url,
            options.method,
            key,
            options.expires_at(),
        ))
    }
}
