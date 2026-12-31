use std::path::PathBuf;

use athenna::prelude::*;

/// Where the pages are.
#[section("site")]
#[derive(Debug, Clone)]
pub struct SiteConfig {
    /// The folder that `docs:build` writes and that the server reads, from `SITE_FOLDER`.
    #[env("SITE_FOLDER", default = "build/site")]
    pub folder: PathBuf,
}

/// The images and the script of the theme change with a deploy, so a browser asks again
/// after one day. The files of Vite have a hash and stay for a year.
#[config]
fn http() -> HttpConfig {
    let mut config = HttpConfig::default();

    config.static_files.cache = vec![(
        "/images/*".into(),
        CacheHeaders::new().public().max_age(1.days()),
    )];

    config
}
