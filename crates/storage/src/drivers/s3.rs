use std::time::{Duration, SystemTime};

use athenna_common::HttpClient;
use athenna_config::Env;
use futures_util::{StreamExt, TryStreamExt};
use http::Method;
use http::header::{CONTENT_TYPE, HeaderName, HeaderValue};
use object_store::aws::{AmazonS3, AmazonS3Builder, AmazonS3ConfigKey};
use object_store::list::{PaginatedListOptions, PaginatedListStore};
use object_store::path::Path;
use object_store::signer::Signer;
use object_store::{
    Attribute, Attributes, CopyOptions, GetOptions, GetRange, ObjectStore, PutMultipartOptions,
    PutPayload, RetryConfig, WriteMultipart,
};
use tokio::io::AsyncReadExt;
use tokio_util::io::StreamReader;

use crate::{
    Acl, DiskConfig, Driver, FileStream, ListFile, ListOptions, ListResult, PutOptions,
    PutProgress, PutStreamOptions, ReadRange, S3UrlHelper, SignedUrlMethod, SignedUrlOptions,
    SignedUrlResult, StatResult, StorageError,
};

/// The longest a signed URL of S3 lasts: 7 days.
const MAX_EXPIRES_IN: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The driver `s3`: the files are in a bucket of S3, or of a service that speaks its API,
/// as R2 and MinIO. It needs the feature `s3`.
///
/// Without `credentials()`, it uses the ones of the machine: the variables `AWS_*`, as
/// `AWS_ACCESS_KEY_ID`, and the role of the server, in EKS, ECS or EC2. A stream is sent in
/// parts of 5 MiB, 4 at a time, so an upload uses about 20 MiB of memory whatever its size.
///
/// # Examples
///
/// ```
/// use athenna_storage::{DiskConfig, S3Driver};
///
/// let driver = S3Driver::new("s3", &DiskConfig::s3("photos".into()).region("sa-east-1".into())).unwrap();
///
/// assert_eq!(driver.bucket(), "photos");
/// ```
#[derive(Debug)]
pub struct S3Driver {
    store: AmazonS3,
    bucket: String,
    config: DiskConfig,
}

impl S3Driver {
    /// The driver of a disk with a `bucket`.
    ///
    /// # Errors
    ///
    /// Fails with [`StorageError::MissingOption`] when the disk has no `bucket`, and with
    /// [`StorageError::S3`] when an option is not valid, as an `endpoint` that is not a URL.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{DiskConfig, S3Driver};
    ///
    /// assert!(S3Driver::new("s3", &DiskConfig::s3("photos".into())).is_ok());
    /// assert!(S3Driver::new("s3", &DiskConfig::new("s3")).is_err());
    /// ```
    pub fn new(_disk: &str, config: &DiskConfig) -> Result<Self, StorageError> {
        let bucket = filled(config.bucket.as_deref()).ok_or(StorageError::MissingOption {
            driver: "s3".into(),
            option: "bucket",
        })?;
        let mut builder = AmazonS3Builder::new();
        let key = config.key.as_ref().filter(|key| !key.expose().is_empty());
        let secret = config
            .secret
            .as_ref()
            .filter(|secret| !secret.expose().is_empty());

        match (key, secret) {
            (Some(key), Some(secret)) => {
                builder = builder
                    .with_access_key_id(key.expose())
                    .with_secret_access_key(secret.expose());
            }
            _ => {
                for (name, value) in variables() {
                    if let Ok(key) = name.to_ascii_lowercase().parse::<AmazonS3ConfigKey>() {
                        builder = builder.with_config(key, value);
                    }
                }
            }
        }

        let region = filled(config.region.as_deref())
            .or_else(|| variable("AWS_REGION"))
            .or_else(|| variable("AWS_DEFAULT_REGION"))
            .unwrap_or_else(|| "us-east-1".into());
        let path_style = config.path_style.unwrap_or(false);

        builder = builder
            .with_bucket_name(&bucket)
            .with_region(region)
            .with_virtual_hosted_style_request(!path_style)
            .with_retry(RetryConfig {
                max_retries: 2,
                retry_timeout: Duration::from_secs(30),
                ..RetryConfig::default()
            });

        if let Some(endpoint) = filled(config.endpoint.as_deref()) {
            let endpoint = endpoint.trim_end_matches('/');
            let endpoint = match path_style {
                true => endpoint.to_string(),
                false => bucket_host(endpoint, &bucket)?,
            };

            builder = builder
                .with_allow_http(endpoint.starts_with("http://"))
                .with_endpoint(endpoint);
        }

        let store = builder.build().map_err(|error| s3_error("", error))?;

        Ok(Self {
            store,
            bucket,
            config: config.clone(),
        })
    }

    /// The bucket of the disk.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{DiskConfig, S3Driver};
    ///
    /// assert_eq!(S3Driver::new("s3", &DiskConfig::s3("photos".into())).unwrap().bucket(), "photos");
    /// ```
    pub fn bucket(&self) -> &str {
        &self.bucket
    }

    /// The client of S3, from the crate `object_store`, for what this driver does not do.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{DiskConfig, S3Driver};
    ///
    /// let driver = S3Driver::new("s3", &DiskConfig::s3("photos".into())).unwrap();
    ///
    /// assert!(driver.client().to_string().contains("photos"));
    /// ```
    pub fn client(&self) -> &AmazonS3 {
        &self.store
    }

    /// The type and the metadata of a file, as S3 keeps them.
    fn attributes(key: &str, options: &PutOptions) -> Attributes {
        let mut attributes = Attributes::new();

        attributes.insert(Attribute::ContentType, options.content_type_of(key).into());

        let headers = [
            (Attribute::ContentDisposition, &options.content_disposition),
            (Attribute::ContentEncoding, &options.content_encoding),
            (Attribute::CacheControl, &options.cache_control),
        ];

        for (attribute, value) in headers {
            if let Some(value) = value {
                attributes.insert(attribute, value.clone().into());
            }
        }

        for (name, value) in &options.metadata {
            attributes.insert(
                Attribute::Metadata(name.clone().into()),
                value.clone().into(),
            );
        }

        attributes
    }

    /// Give the file an ACL, with a request signed by the client, as `object_store` does
    /// not send ACLs.
    async fn acl(&self, key: &str, acl: Option<Acl>) -> Result<(), StorageError> {
        let Some(acl) = acl else {
            return Ok(());
        };
        let header = HeaderName::from_static("x-amz-acl");
        let options = object_store::signer::SignedUrlOptions::default()
            .with_query([("acl", "")])
            .with_signed_header(header, HeaderValue::from_static(acl.as_str()));
        let url = self
            .store
            .signed_url_opts(Method::PUT, &path(key)?, Duration::from_secs(60), &options)
            .await
            .map_err(|error| s3_error(key, error))?;
        let response = HttpClient::put(url.to_string())
            .header("x-amz-acl", acl.as_str())
            .header("content-length", "0")
            .await
            .map_err(|error| StorageError::S3 {
                reason: error.to_string(),
            })?;

        match response.ok {
            true => Ok(()),
            false => Err(StorageError::S3 {
                reason: format!(
                    "the ACL of the file was refused with {}",
                    response.status_code
                ),
            }),
        }
    }

    /// The options of a read of a part of the file.
    fn read(range: Option<ReadRange>, head: bool) -> GetOptions {
        let range = range.map(|range| match range.end {
            Some(end) => GetRange::Bounded(range.start..end),
            None => GetRange::Offset(range.start),
        });

        GetOptions {
            range,
            head,
            ..GetOptions::default()
        }
    }

    /// An empty read when a part starts after the end of the file, as `fs` and `fake` do,
    /// where S3 refuses it.
    async fn past_the_end(&self, key: &str, range: Option<ReadRange>) -> Option<()> {
        let range = range?;
        let stat = self.stat(key).await.ok()?;

        (range.start >= stat.size).then_some(())
    }
}

impl Driver for S3Driver {
    async fn stat(&self, key: &str) -> Result<StatResult, StorageError> {
        let result = self
            .store
            .get_opts(&path(key)?, Self::read(None, true))
            .await
            .map_err(|error| s3_error(key, error))?;
        let mut stat = StatResult::new(key, result.meta.size);

        stat.content_type = result
            .attributes
            .get(&Attribute::ContentType)
            .map(|value| value.to_string());
        stat.last_modified = Some(SystemTime::from(result.meta.last_modified));
        stat.etag = result.meta.e_tag.clone();
        stat.metadata = result
            .attributes
            .iter()
            .filter_map(|(attribute, value)| match attribute {
                Attribute::Metadata(name) => Some((name.to_string(), value.to_string())),
                _ => None,
            })
            .collect();

        Ok(stat)
    }

    async fn get_buffer(
        &self,
        key: &str,
        range: Option<ReadRange>,
    ) -> Result<Vec<u8>, StorageError> {
        let result = match self
            .store
            .get_opts(&path(key)?, Self::read(range, false))
            .await
        {
            Ok(result) => result,
            Err(error) => {
                return match self.past_the_end(key, range).await {
                    Some(()) => Ok(Vec::new()),
                    None => Err(s3_error(key, error)),
                };
            }
        };
        let bytes = result.bytes().await.map_err(|error| s3_error(key, error))?;

        Ok(bytes.to_vec())
    }

    async fn get_stream(
        &self,
        key: &str,
        range: Option<ReadRange>,
    ) -> Result<FileStream, StorageError> {
        let result = match self
            .store
            .get_opts(&path(key)?, Self::read(range, false))
            .await
        {
            Ok(result) => result,
            Err(error) => {
                return match self.past_the_end(key, range).await {
                    Some(()) => Ok(FileStream::from_bytes(Vec::new())),
                    None => Err(s3_error(key, error)),
                };
            }
        };
        let stream = result.into_stream().map_err(std::io::Error::other);

        Ok(FileStream::new(StreamReader::new(stream)))
    }

    async fn put(
        &self,
        key: &str,
        content: Vec<u8>,
        options: PutOptions,
    ) -> Result<(), StorageError> {
        let attributes = Self::attributes(key, &options);

        self.store
            .put_opts(&path(key)?, PutPayload::from(content), attributes.into())
            .await
            .map_err(|error| s3_error(key, error))?;

        self.acl(key, options.acl).await
    }

    async fn put_stream(
        &self,
        key: &str,
        mut stream: FileStream,
        options: PutStreamOptions,
    ) -> Result<(), StorageError> {
        let part_size = options.part_size.max(5 * 1024 * 1024);
        let mut first = Vec::new();

        (&mut stream)
            .take(part_size as u64)
            .read_to_end(&mut first)
            .await
            .map_err(|error| StorageError::io(key, &error))?;

        // A stream smaller than a part goes in one request, as an empty one.
        if first.len() < part_size {
            options.progress(first.len() as u64);

            return self.put(key, first, options.put).await;
        }

        let attributes = Self::attributes(key, &options.put);
        let upload = self
            .store
            .put_multipart_opts(&path(key)?, PutMultipartOptions::from(attributes))
            .await
            .map_err(|error| s3_error(key, error))?;
        let mut writer = WriteMultipart::new_with_chunk_size(upload, part_size);
        let progress = |loaded: u64| {
            if let Some(on_progress) = &options.on_progress {
                let mut progress = PutProgress::new(loaded);

                progress.part = Some(loaded.div_ceil(part_size as u64));
                on_progress(progress);
            }
        };
        let mut loaded = first.len() as u64;

        writer.write(&first);
        drop(first);
        progress(loaded);

        let mut buffer = vec![0; 64 * 1024];
        let sent: Result<(), StorageError> = async {
            loop {
                writer
                    .wait_for_capacity(options.queue_size.max(1))
                    .await
                    .map_err(|error| s3_error(key, error))?;

                let read = stream
                    .read(&mut buffer)
                    .await
                    .map_err(|error| StorageError::io(key, &error))?;
                let Some(chunk) = buffer.get(..read).filter(|chunk| !chunk.is_empty()) else {
                    return Ok(());
                };

                writer.write(chunk);
                loaded += read as u64;
                progress(loaded);
            }
        }
        .await;

        if let Err(error) = sent {
            let _ = writer.abort().await;

            return Err(error);
        }

        writer
            .finish()
            .await
            .map_err(|error| s3_error(key, error))?;

        self.acl(key, options.put.acl).await
    }

    async fn copy(&self, from: &str, to: &str) -> Result<(), StorageError> {
        self.store
            .copy_opts(&path(from)?, &path(to)?, CopyOptions::default())
            .await
            .map_err(|error| s3_error(from, error))
    }

    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        let locations = futures_util::stream::iter([Ok(path(key)?)]).boxed();

        self.store
            .delete_stream(locations)
            .try_for_each(|_| async { Ok(()) })
            .await
            .or_else(|error| match error {
                object_store::Error::NotFound { .. } => Ok(()),
                error => Err(s3_error(key, error)),
            })
    }

    async fn delete_all(&self, prefix: &str) -> Result<(), StorageError> {
        let folder = match prefix {
            "" => None,
            prefix => Some(path(prefix)?),
        };
        let locations = self
            .store
            .list(folder.as_ref())
            .map_ok(|meta| meta.location)
            .boxed();

        self.store
            .delete_stream(locations)
            .try_for_each(|_| async { Ok(()) })
            .await
            .map_err(|error| s3_error(prefix, error))
    }

    async fn list(&self, prefix: &str, options: ListOptions) -> Result<ListResult, StorageError> {
        let folder = match prefix {
            "" => None,
            prefix => Some(format!("{prefix}/")),
        };
        let request = PaginatedListOptions {
            offset: options.cursor,
            max_keys: Some(options.limit),
            ..PaginatedListOptions::default()
        };

        let page = self
            .store
            .list_paginated(folder.as_deref(), request)
            .await
            .map_err(|error| s3_error(prefix, error))?;
        let files: Vec<ListFile> = page
            .result
            .objects
            .into_iter()
            .map(|meta| {
                let mut file = ListFile::new(meta.location.to_string(), meta.size);

                file.last_modified = Some(SystemTime::from(meta.last_modified));
                file
            })
            .collect();
        let next_cursor = match page.page_token {
            Some(_) => files.last().map(|file| file.key.clone()),
            None => None,
        };

        Ok(ListResult::new(files, next_cursor))
    }

    fn url(&self, key: &str) -> Result<String, StorageError> {
        Ok(S3UrlHelper::build_url(&self.config, key))
    }

    fn parse_url(&self, url: &str) -> Option<String> {
        S3UrlHelper::parse_url(&self.config, url)
    }

    async fn get_signed_url(
        &self,
        key: &str,
        options: SignedUrlOptions,
    ) -> Result<SignedUrlResult, StorageError> {
        if options.expires_in > MAX_EXPIRES_IN {
            return Err(StorageError::ExpiresTooLate {
                seconds: options.expires_in.as_secs(),
            });
        }

        let mut signing = object_store::signer::SignedUrlOptions::default();
        let method = match options.method {
            SignedUrlMethod::Get => {
                let query = [
                    ("response-content-type", &options.response_content_type),
                    ("response-content-disposition", &options.content_disposition),
                ];

                for (name, value) in query {
                    if let Some(value) = value {
                        signing = signing.with_query([(name, value.as_str())]);
                    }
                }

                Method::GET
            }
            SignedUrlMethod::Put => {
                if let Some(content_type) = &options.content_type {
                    let value =
                        HeaderValue::from_str(content_type).map_err(|_| StorageError::S3 {
                            reason: "the content type has a character that a header cannot have"
                                .into(),
                        })?;

                    signing = signing.with_signed_header(CONTENT_TYPE, value);
                }

                Method::PUT
            }
        };
        let url = self
            .store
            .signed_url_opts(method, &path(key)?, options.expires_in, &signing)
            .await
            .map_err(|error| s3_error(key, error))?;

        Ok(SignedUrlResult::new(
            url.to_string(),
            options.method,
            key,
            options.expires_at(),
        ))
    }
}

/// The path of `object_store` of a key, already checked.
fn path(key: &str) -> Result<Path, StorageError> {
    Path::parse(key).map_err(|_| StorageError::InvalidKey {
        key: key.into(),
        reason: "S3 does not accept it",
    })
}

/// The error of S3, with [`StorageError::NotFound`] for a file that does not exist.
fn s3_error(key: &str, error: object_store::Error) -> StorageError {
    match error {
        object_store::Error::NotFound { .. } => StorageError::NotFound { key: key.into() },
        error => StorageError::S3 {
            reason: error.to_string(),
        },
    }
}

/// The endpoint with the bucket in its host, as the SDK of AWS does without path style.
fn bucket_host(endpoint: &str, bucket: &str) -> Result<String, StorageError> {
    let mut url = url::Url::parse(endpoint).map_err(|_| StorageError::S3 {
        reason: "the endpoint of the disk is not a URL".into(),
    })?;
    let host = url.host_str().unwrap_or_default().to_string();

    url.set_host(Some(&format!("{bucket}.{host}")))
        .map_err(|_| StorageError::S3 {
            reason: "the bucket does not fit in the host of the endpoint".into(),
        })?;

    Ok(url.to_string().trim_end_matches('/').to_string())
}

/// The variables `AWS_*` of the process and of the `.env` files, which win.
fn variables() -> Vec<(String, String)> {
    let mut variables: Vec<(String, String)> = std::env::vars()
        .filter(|(name, _)| name.starts_with("AWS_"))
        .collect();

    for (name, value) in Env::variables() {
        if name.starts_with("AWS_") {
            variables.retain(|(other, _)| *other != name);
            variables.push((name, value.expose().clone()));
        }
    }

    variables
}

/// A variable of the process or of the `.env` files.
/// The text, when it is not empty: an empty option is no option.
fn filled(value: Option<&str>) -> Option<String> {
    value.filter(|value| !value.is_empty()).map(str::to_string)
}

fn variable(name: &str) -> Option<String> {
    athenna_config::env::<Option<String>, _>(name, None::<String>)
}
