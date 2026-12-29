use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use athenna_common::__private::with_exposed_secrets;
use athenna_config::Config;

use crate::drivers::{FakeDriver, FsDriver};
use crate::{
    Disk, DiskConfig, FileStream, ListOptions, ListResult, PutOptions, PutStreamOptions, ReadRange,
    SignedUrlOptions, SignedUrlResult, StatResult, StorageConfig, StorageError,
};

/// What a driver of files does: the `fs`, `s3` and `fake` drivers, or one of the project,
/// created with [`DriverFactory::create_driver()`].
///
/// The keys that a driver receives are already checked: they have no `..`, no `\`, no
/// `/` at the start and are never empty. A method that the driver cannot do keeps its
/// default, which fails with [`StorageError::NotSupported`].
///
/// # Examples
///
/// ```
/// use athenna_storage::{
///     Driver, DriverFactory, FileStream, ListOptions, ListResult, PutOptions, ReadRange,
///     StatResult, StorageError,
/// };
///
/// /// Keeps nothing and finds nothing.
/// struct NullDriver;
///
/// impl Driver for NullDriver {
///     async fn stat(&self, key: &str) -> Result<StatResult, StorageError> {
///         Err(StorageError::NotFound { key: key.into() })
///     }
///
///     async fn get_stream(&self, key: &str, _range: Option<ReadRange>) -> Result<FileStream, StorageError> {
///         Err(StorageError::NotFound { key: key.into() })
///     }
///
///     async fn put(&self, _key: &str, _content: Vec<u8>, _options: PutOptions) -> Result<(), StorageError> {
///         Ok(())
///     }
///
///     async fn copy(&self, from: &str, _to: &str) -> Result<(), StorageError> {
///         Err(StorageError::NotFound { key: from.into() })
///     }
///
///     async fn delete(&self, _key: &str) -> Result<(), StorageError> {
///         Ok(())
///     }
///
///     async fn delete_all(&self, _prefix: &str) -> Result<(), StorageError> {
///         Ok(())
///     }
///
///     async fn list(&self, _prefix: &str, _options: ListOptions) -> Result<ListResult, StorageError> {
///         Ok(ListResult::default())
///     }
/// }
///
/// DriverFactory::create_driver("null", |_disk, _config| Ok(NullDriver));
/// ```
pub trait Driver: Send + Sync + 'static {
    /// If the file exists. By default, [`Driver::stat()`] without [`StorageError::NotFound`].
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot reach the files.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Driver;
    ///
    /// let exists = driver.exists("a.txt").await?;
    /// # Ok(())
    /// # }
    /// ```
    fn exists(&self, key: &str) -> impl Future<Output = Result<bool, StorageError>> + Send {
        async move {
            match self.stat(key).await {
                Ok(_) => Ok(true),
                Err(StorageError::NotFound { .. }) => Ok(false),
                Err(error) => Err(error),
            }
        }
    }

    /// The information of the file.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotFound`] when the file does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Driver;
    ///
    /// let size = driver.stat("a.txt").await?.size;
    /// # Ok(())
    /// # }
    /// ```
    fn stat(&self, key: &str) -> impl Future<Output = Result<StatResult, StorageError>> + Send;

    /// The bytes of the file, or of a part of it. By default, all of
    /// [`Driver::get_stream()`].
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotFound`] when the file does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::{Driver, ReadRange};
    ///
    /// let start = driver.get_buffer("a.txt", Some(ReadRange::new(..4))).await?;
    /// # Ok(())
    /// # }
    /// ```
    fn get_buffer(
        &self,
        key: &str,
        range: Option<ReadRange>,
    ) -> impl Future<Output = Result<Vec<u8>, StorageError>> + Send {
        async move {
            let stream = self.get_stream(key, range).await?;

            stream
                .bytes()
                .await
                .map_err(|error| StorageError::io(key, &error))
        }
    }

    /// The bytes of the file as they arrive, or of a part of it.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotFound`] when the file does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Driver;
    ///
    /// let stream = driver.get_stream("a.txt", None).await?;
    /// # Ok(())
    /// # }
    /// ```
    fn get_stream(
        &self,
        key: &str,
        range: Option<ReadRange>,
    ) -> impl Future<Output = Result<FileStream, StorageError>> + Send;

    /// Write the file, replacing the one with the same key.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::{Driver, PutOptions};
    ///
    /// driver.put("a.txt", b"hello".to_vec(), PutOptions::default()).await?;
    /// # Ok(())
    /// # }
    /// ```
    fn put(
        &self,
        key: &str,
        content: Vec<u8>,
        options: PutOptions,
    ) -> impl Future<Output = Result<(), StorageError>> + Send;

    /// Write the file from a stream, replacing the one with the same key. By default, it
    /// reads the whole stream and calls [`Driver::put()`].
    ///
    /// # Errors
    ///
    /// Fails when the stream fails or the file cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::{Driver, FileStream, PutStreamOptions};
    ///
    /// let stream = FileStream::from_bytes(b"hello".to_vec());
    ///
    /// driver.put_stream("a.txt", stream, PutStreamOptions::default()).await?;
    /// # Ok(())
    /// # }
    /// ```
    fn put_stream(
        &self,
        key: &str,
        stream: FileStream,
        options: PutStreamOptions,
    ) -> impl Future<Output = Result<(), StorageError>> + Send {
        async move {
            let content = stream
                .bytes()
                .await
                .map_err(|error| StorageError::io(key, &error))?;

            options.progress(content.len() as u64);
            self.put(key, content, options.put).await
        }
    }

    /// Copy the file to another key of the same disk, with its type and metadata.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotFound`] when the file does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Driver;
    ///
    /// driver.copy("a.txt", "b.txt").await?;
    /// # Ok(())
    /// # }
    /// ```
    fn copy(&self, from: &str, to: &str) -> impl Future<Output = Result<(), StorageError>> + Send;

    /// Move the file to another key of the same disk. By default, [`Driver::copy()`] and
    /// [`Driver::delete()`].
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotFound`] when the file does not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Driver;
    ///
    /// driver.move_to("a.txt", "b.txt").await?;
    /// # Ok(())
    /// # }
    /// ```
    fn move_to(
        &self,
        from: &str,
        to: &str,
    ) -> impl Future<Output = Result<(), StorageError>> + Send {
        async move {
            if from == to {
                return self.stat(from).await.map(|_| ());
            }

            self.copy(from, to).await?;
            self.delete(from).await
        }
    }

    /// Delete the file. A file that does not exist is not an error.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be deleted.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Driver;
    ///
    /// driver.delete("a.txt").await?;
    /// # Ok(())
    /// # }
    /// ```
    fn delete(&self, key: &str) -> impl Future<Output = Result<(), StorageError>> + Send;

    /// Delete the files of a folder, as `users` for `users/1.png`, or of the whole disk
    /// for `""`.
    ///
    /// # Errors
    ///
    /// Fails when a file cannot be deleted.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Driver;
    ///
    /// driver.delete_all("users").await?;
    /// # Ok(())
    /// # }
    /// ```
    fn delete_all(&self, prefix: &str) -> impl Future<Output = Result<(), StorageError>> + Send;

    /// One page of the files of a folder, in the order of their keys, with the files of
    /// its folders.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot reach the files.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::{Driver, ListOptions};
    ///
    /// let page = driver.list("users", ListOptions::default()).await?;
    /// # Ok(())
    /// # }
    /// ```
    fn list(
        &self,
        prefix: &str,
        options: ListOptions,
    ) -> impl Future<Output = Result<ListResult, StorageError>> + Send;

    /// The public URL of the file.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotSupported`] when the driver has no URL.
    ///
    /// # Examples
    ///
    /// ```
    /// # fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::Driver;
    ///
    /// let url = driver.url("a.txt")?;
    /// # Ok(())
    /// # }
    /// ```
    fn url(&self, key: &str) -> Result<String, StorageError> {
        let _ = key;

        Err(unsupported("url"))
    }

    /// The key of a URL of [`Driver::url()`], or of a key. `None` when the URL is not of
    /// this disk.
    ///
    /// # Examples
    ///
    /// ```
    /// # fn run(driver: athenna_storage::FakeDriver) {
    /// use athenna_storage::Driver;
    ///
    /// let key = driver.parse_url("https://fake.storage/a.txt");
    /// # }
    /// ```
    fn parse_url(&self, url: &str) -> Option<String> {
        let _ = url;

        None
    }

    /// A URL that lets its holder read or write the file for a while, without credentials.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotSupported`] when the driver cannot sign URLs.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn run(driver: athenna_storage::FakeDriver) -> Result<(), athenna_storage::StorageError> {
    /// use athenna_storage::{Driver, SignedUrlOptions};
    ///
    /// let signed = driver.get_signed_url("a.txt", SignedUrlOptions::default()).await?;
    /// # Ok(())
    /// # }
    /// ```
    fn get_signed_url(
        &self,
        key: &str,
        options: SignedUrlOptions,
    ) -> impl Future<Output = Result<SignedUrlResult, StorageError>> + Send {
        let _ = (key, options);

        async { Err(unsupported("get_signed_url")) }
    }
}

/// The error of a method that the driver does not have. [`Disk`] adds the name of the
/// driver.
fn unsupported(method: &'static str) -> StorageError {
    StorageError::NotSupported {
        driver: String::new(),
        method,
    }
}

/// What a method of [`DynDriver`] returns.
pub(crate) type Run<'a, T> = Pin<Box<dyn Future<Output = Result<T, StorageError>> + Send + 'a>>;

/// [`Driver`] for any driver, so a disk keeps any of them.
pub(crate) trait DynDriver: Send + Sync {
    fn exists<'a>(&'a self, key: &'a str) -> Run<'a, bool>;
    fn stat<'a>(&'a self, key: &'a str) -> Run<'a, StatResult>;
    fn get_buffer<'a>(&'a self, key: &'a str, range: Option<ReadRange>) -> Run<'a, Vec<u8>>;
    fn get_stream<'a>(&'a self, key: &'a str, range: Option<ReadRange>) -> Run<'a, FileStream>;
    fn put<'a>(&'a self, key: &'a str, content: Vec<u8>, options: PutOptions) -> Run<'a, ()>;
    fn put_stream<'a>(
        &'a self,
        key: &'a str,
        stream: FileStream,
        options: PutStreamOptions,
    ) -> Run<'a, ()>;
    fn copy<'a>(&'a self, from: &'a str, to: &'a str) -> Run<'a, ()>;
    fn move_to<'a>(&'a self, from: &'a str, to: &'a str) -> Run<'a, ()>;
    fn delete<'a>(&'a self, key: &'a str) -> Run<'a, ()>;
    fn delete_all<'a>(&'a self, prefix: &'a str) -> Run<'a, ()>;
    fn list<'a>(&'a self, prefix: &'a str, options: ListOptions) -> Run<'a, ListResult>;
    fn url(&self, key: &str) -> Result<String, StorageError>;
    fn parse_url(&self, url: &str) -> Option<String>;
    fn get_signed_url<'a>(
        &'a self,
        key: &'a str,
        options: SignedUrlOptions,
    ) -> Run<'a, SignedUrlResult>;
    fn as_any(&self) -> &dyn Any;
}

impl<D: Driver> DynDriver for D {
    fn exists<'a>(&'a self, key: &'a str) -> Run<'a, bool> {
        Box::pin(Driver::exists(self, key))
    }

    fn stat<'a>(&'a self, key: &'a str) -> Run<'a, StatResult> {
        Box::pin(Driver::stat(self, key))
    }

    fn get_buffer<'a>(&'a self, key: &'a str, range: Option<ReadRange>) -> Run<'a, Vec<u8>> {
        Box::pin(Driver::get_buffer(self, key, range))
    }

    fn get_stream<'a>(&'a self, key: &'a str, range: Option<ReadRange>) -> Run<'a, FileStream> {
        Box::pin(Driver::get_stream(self, key, range))
    }

    fn put<'a>(&'a self, key: &'a str, content: Vec<u8>, options: PutOptions) -> Run<'a, ()> {
        Box::pin(Driver::put(self, key, content, options))
    }

    fn put_stream<'a>(
        &'a self,
        key: &'a str,
        stream: FileStream,
        options: PutStreamOptions,
    ) -> Run<'a, ()> {
        Box::pin(Driver::put_stream(self, key, stream, options))
    }

    fn copy<'a>(&'a self, from: &'a str, to: &'a str) -> Run<'a, ()> {
        Box::pin(Driver::copy(self, from, to))
    }

    fn move_to<'a>(&'a self, from: &'a str, to: &'a str) -> Run<'a, ()> {
        Box::pin(Driver::move_to(self, from, to))
    }

    fn delete<'a>(&'a self, key: &'a str) -> Run<'a, ()> {
        Box::pin(Driver::delete(self, key))
    }

    fn delete_all<'a>(&'a self, prefix: &'a str) -> Run<'a, ()> {
        Box::pin(Driver::delete_all(self, prefix))
    }

    fn list<'a>(&'a self, prefix: &'a str, options: ListOptions) -> Run<'a, ListResult> {
        Box::pin(Driver::list(self, prefix, options))
    }

    fn url(&self, key: &str) -> Result<String, StorageError> {
        Driver::url(self, key)
    }

    fn parse_url(&self, url: &str) -> Option<String> {
        Driver::parse_url(self, url)
    }

    fn get_signed_url<'a>(
        &'a self,
        key: &'a str,
        options: SignedUrlOptions,
    ) -> Run<'a, SignedUrlResult> {
        Box::pin(Driver::get_signed_url(self, key, options))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// What builds the driver of a disk, from its name and its configuration.
type Maker =
    Arc<dyn Fn(&str, &DiskConfig) -> Result<Arc<dyn DynDriver>, StorageError> + Send + Sync>;

/// The drivers, by name.
static DRIVERS: LazyLock<RwLock<BTreeMap<String, Maker>>> = LazyLock::new(|| {
    let mut drivers = BTreeMap::new();

    drivers.insert("fake".to_string(), maker(FakeDriver::new));
    drivers.insert("fs".to_string(), maker(FsDriver::new));
    #[cfg(feature = "s3")]
    drivers.insert("s3".to_string(), maker(crate::drivers::S3Driver::new));

    RwLock::new(drivers)
});

/// The drivers already built, by the name and the configuration of their disk.
static CACHE: LazyLock<RwLock<HashMap<String, Arc<dyn DynDriver>>>> =
    LazyLock::new(Default::default);

/// The most drivers kept, so a program that changes the configuration a lot, as the
/// tests, does not grow forever.
const CACHE_LIMIT: usize = 256;

fn maker<D: Driver>(
    make: impl Fn(&str, &DiskConfig) -> Result<D, StorageError> + Send + Sync + 'static,
) -> Maker {
    Arc::new(move |disk, config| Ok(Arc::new(make(disk, config)?) as Arc<dyn DynDriver>))
}

/// The drivers of the disks: the ones that exist, and the ones that the project creates.
///
/// A disk builds its driver once, and builds it again when its configuration changes.
///
/// # Examples
///
/// ```
/// use athenna_storage::DriverFactory;
///
/// assert!(DriverFactory::available_drivers().contains(&"fs".to_string()));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct DriverFactory;

impl DriverFactory {
    /// The names of the drivers, as `fake` and `fs`, and `s3` with the feature `s3`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DriverFactory;
    ///
    /// assert!(DriverFactory::available_drivers().contains(&"fake".to_string()));
    /// ```
    pub fn available_drivers() -> Vec<String> {
        DRIVERS
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    /// Create a driver, or replace one with the same name. `make` receives the name of the
    /// disk and its configuration.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{DriverFactory, FakeDriver};
    ///
    /// DriverFactory::create_driver("memory", |disk, config| FakeDriver::new(disk, config));
    ///
    /// assert!(DriverFactory::available_drivers().contains(&"memory".to_string()));
    /// ```
    pub fn create_driver<D: Driver>(
        name: impl Into<String>,
        make: impl Fn(&str, &DiskConfig) -> Result<D, StorageError> + Send + Sync + 'static,
    ) {
        DRIVERS
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.into(), maker(make));

        Self::clear_cache();
    }

    /// The disk of a name of `storage.disks`, with its driver. `default` is the disk of
    /// `storage.default`.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::NotConfigured`] when the disk is not in the
    /// configuration, [`StorageError::DriverNotFound`] when its driver does not exist, and
    /// with the error of its driver, as [`StorageError::MissingOption`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DriverFactory;
    ///
    /// assert_eq!(DriverFactory::fabricate("fake").unwrap().name(), "fake");
    /// assert!(DriverFactory::fabricate("nothing").is_err());
    /// ```
    pub fn fabricate(disk: &str) -> Result<Disk, StorageError> {
        let storage = Config::get::<StorageConfig>();
        let name = match disk {
            "default" => storage.default.as_str(),
            disk => disk,
        };
        let config = storage
            .disks
            .get(name)
            .ok_or_else(|| StorageError::NotConfigured { disk: name.into() })?;

        Self::fabricate_with(name, config.clone())
    }

    /// The disk of a name, with a configuration that is not in `storage.disks`.
    pub(crate) fn fabricate_with(disk: &str, config: DiskConfig) -> Result<Disk, StorageError> {
        let options = with_exposed_secrets(|| serde_json::to_string(&config)).unwrap_or_default();
        let key = format!("{disk}\n{options}");
        let cached = CACHE
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned();

        let driver = match cached {
            Some(driver) => driver,
            None => {
                let make = DRIVERS
                    .read()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get(&config.driver)
                    .cloned()
                    .ok_or_else(|| StorageError::DriverNotFound {
                        driver: config.driver.clone(),
                    })?;
                let driver = make(disk, &config)?;
                let mut cache = CACHE.write().unwrap_or_else(PoisonError::into_inner);

                if cache.len() >= CACHE_LIMIT {
                    cache.clear();
                }

                cache.insert(key, driver.clone());
                driver
            }
        };

        Ok(Disk::new(disk, config, driver))
    }

    /// Forget the drivers already built, so each disk builds its driver again.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::DriverFactory;
    ///
    /// DriverFactory::clear_cache();
    /// ```
    pub fn clear_cache() {
        CACHE
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}
