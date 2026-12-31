//! The Vite server that runs while you develop, found by the file with its URL.

use std::fs;

use crate::config::{ViteConfig, full};

/// The URL of the Vite server, without a `/` at the end. The file is read each time, so the
/// server may start and stop while the application runs.
pub(crate) fn url(config: &ViteConfig) -> Option<String> {
    let text = fs::read_to_string(full(&config.hot_file)).ok()?;
    let url = text.trim().trim_end_matches('/');

    (url.starts_with("http://") || url.starts_with("https://")).then(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::url;
    use crate::ViteConfig;

    fn read(text: &str) -> Option<String> {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("hot");

        std::fs::write(&file, text).unwrap();
        url(&ViteConfig {
            hot_file: file.display().to_string(),
            ..ViteConfig::default()
        })
    }

    #[test]
    fn the_url_has_no_slash_and_no_line_at_the_end() {
        assert_eq!(
            read("http://localhost:5173/\n").as_deref(),
            Some("http://localhost:5173")
        );
    }

    #[test]
    fn a_file_that_has_no_url_is_not_a_server() {
        assert_eq!(read(""), None);
        assert_eq!(read("javascript:alert(1)"), None);
    }
}
