//! What the tests share: a hot file that points to a Vite server.
#![allow(clippy::unwrap_used, dead_code)]

use athenna_config::Config;
use tempfile::TempDir;

pub const URL: &str = "http://localhost:5173";

pub fn build() {
    Config::set("vite.manifest_file", "tests/fixtures/manifest.json").unwrap();
    Config::set("vite.hot_file", "tests/fixtures/missing").unwrap();
}

/// The Vite server runs until the folder is dropped.
pub fn server() -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("hot");

    std::fs::write(&file, URL).unwrap();
    Config::set("vite.hot_file", file.display().to_string()).unwrap();
    folder
}
