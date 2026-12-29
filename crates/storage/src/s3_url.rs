use athenna_common::Url;

use crate::DiskConfig;

/// The public URLs of the files of an S3 disk, built and read without reaching S3.
///
/// # Examples
///
/// ```
/// use athenna_storage::{DiskConfig, S3UrlHelper};
///
/// let disk = DiskConfig::s3("photos".into()).region("sa-east-1".into());
///
/// assert_eq!(S3UrlHelper::build_url(&disk, "a b.png"), "https://photos.s3.sa-east-1.amazonaws.com/a%20b.png");
/// ```
#[derive(Debug, Clone, Copy)]
pub struct S3UrlHelper;

impl S3UrlHelper {
    /// The public URL of a key: the `url` of the disk, its `endpoint` with the bucket in
    /// the path, or the address of AWS with the bucket in the host.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{DiskConfig, S3UrlHelper};
    ///
    /// let cdn = DiskConfig::s3("photos".into()).url("https://cdn.example.com".into());
    /// let minio = DiskConfig::s3("photos".into()).endpoint("http://localhost:9000/".into());
    ///
    /// assert_eq!(S3UrlHelper::build_url(&cdn, "a.png"), "https://cdn.example.com/a.png");
    /// assert_eq!(S3UrlHelper::build_url(&minio, "a.png"), "http://localhost:9000/photos/a.png");
    /// assert_eq!(S3UrlHelper::build_url(&DiskConfig::s3("photos".into()), "a.png"), "https://photos.s3.amazonaws.com/a.png");
    /// ```
    pub fn build_url(config: &DiskConfig, key: &str) -> String {
        let bucket = config.bucket.as_deref().unwrap_or_default();

        if let Some(url) = filled(&config.url) {
            return Url::join(url, key);
        }

        if let Some(endpoint) = filled(&config.endpoint) {
            return Url::join(&format!("{}/{bucket}", endpoint.trim_end_matches('/')), key);
        }

        let host = match filled(&config.region) {
            Some(region) => format!("{bucket}.s3.{region}.amazonaws.com"),
            None => format!("{bucket}.s3.amazonaws.com"),
        };

        Url::join(&format!("https://{host}"), key)
    }

    /// The key of a URL of the disk: of its `url`, of AWS with the bucket in the host or
    /// in the path, or of its `endpoint`. A text that is not a URL is already a key.
    /// `None` when the URL is of another place.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_storage::{DiskConfig, S3UrlHelper};
    ///
    /// let disk = DiskConfig::s3("photos".into());
    ///
    /// assert_eq!(S3UrlHelper::parse_url(&disk, "https://photos.s3.us-east-1.amazonaws.com/a%20b.png").as_deref(), Some("a b.png"));
    /// assert_eq!(S3UrlHelper::parse_url(&disk, "https://s3.amazonaws.com/photos/a.png").as_deref(), Some("a.png"));
    /// assert_eq!(S3UrlHelper::parse_url(&disk, "https://example.com/a.png"), None);
    /// ```
    pub fn parse_url(config: &DiskConfig, url: &str) -> Option<String> {
        if url.is_empty() {
            return None;
        }

        if !Url::can_parse(url) {
            return Some(Url::normalize_path(url).to_string()).filter(|key| !key.is_empty());
        }

        if let Some(key) = filled(&config.url).and_then(|base| Url::path_from_base(url, base)) {
            return Some(key);
        }

        let bucket = config.bucket.as_deref().unwrap_or_default();
        let parsed = url::Url::parse(url).ok()?;
        let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
        let prefix = format!("{}.", bucket.to_ascii_lowercase());

        if host.strip_prefix(&prefix).is_some_and(aws_host) {
            let key = Url::normalize_path(parsed.path());

            return match key.is_empty() {
                true => None,
                false => Some(Url::decode_path(key)),
            };
        }

        if aws_host(&host) {
            let origin = parsed.origin().ascii_serialization();

            return Url::path_from_base(url, &format!("{origin}/{bucket}"));
        }

        let endpoint = filled(&config.endpoint).filter(|endpoint| Url::can_parse(endpoint))?;

        Url::path_from_base(url, &format!("{}/{bucket}", endpoint.trim_end_matches('/')))
    }
}

/// The option, when it is not empty: an empty option is no option.
fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|value| !value.is_empty())
}

/// If a host is of S3 in AWS: `s3.amazonaws.com`, `s3.<region>.amazonaws.com` or the old
/// `s3-<region>.amazonaws.com`.
fn aws_host(host: &str) -> bool {
    let Some(name) = host.strip_suffix(".amazonaws.com") else {
        return false;
    };
    let Some(region) = name.strip_prefix("s3") else {
        return false;
    };

    match region.strip_prefix(['.', '-']) {
        None => region.is_empty(),
        Some(region) => {
            !region.is_empty()
                && region
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-')
        }
    }
}
