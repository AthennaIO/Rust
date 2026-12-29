mod fake;
mod fs;
#[cfg(feature = "s3")]
mod s3;

pub use fake::FakeDriver;
pub use fs::FsDriver;
#[cfg(feature = "s3")]
pub use s3::S3Driver;

use athenna_common::Url;

/// The key of a URL of a disk: a text that is not a URL is already a
/// key, and a URL gives its path inside the base of the disk.
pub(crate) fn parse_url(url: &str, base: Option<&str>) -> Option<String> {
    if url.is_empty() {
        return None;
    }

    if !Url::can_parse(url) {
        return Some(Url::normalize_path(url).to_string()).filter(|key| !key.is_empty());
    }

    Url::path_from_base(url, base?)
}

/// The keys of a page of `list()`, already in order: the ones after the cursor, and the
/// cursor of the next page when there are more.
pub(crate) fn page<T>(
    items: impl IntoIterator<Item = T>,
    key: impl Fn(&T) -> &str,
    limit: usize,
) -> (Vec<T>, Option<String>) {
    let mut items: Vec<T> = items.into_iter().take(limit.saturating_add(1)).collect();
    let more = items.len() > limit;

    items.truncate(limit);

    let cursor = match more {
        true => items.last().map(|item| key(item).to_string()),
        false => None,
    };

    (items, cursor)
}
