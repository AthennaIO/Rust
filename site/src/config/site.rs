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
