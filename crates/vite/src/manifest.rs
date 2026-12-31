//! The manifest of `npx vite build`, which tells the file of each entrypoint.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path as StdPath, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::ViteError;
use crate::config::{ViteConfig, full};

/// A file of the build, in the manifest of Vite.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_vite::prelude::*;
///
/// Config::set("vite.manifest_file", "tests/fixtures/manifest.json")?;
///
/// let chunk: ViteChunk = Vite::manifest()?["resources/app/app.tsx"].clone();
///
/// assert!(chunk.is_entry);
/// assert_eq!(chunk.file, "app-B1cD2eF3.js");
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ViteChunk {
    /// The file inside the folder of the build, as `app-B1cD2eF3.js`.
    pub file: String,
    /// The path in the project, as `resources/app/app.tsx`.
    pub src: Option<String>,
    /// If it is in the `entrypoints` of the Vite configuration.
    pub is_entry: bool,
    /// The names of the chunks that it imports.
    pub imports: Vec<String>,
    /// The names of the chunks that it imports only when it needs them.
    pub dynamic_imports: Vec<String>,
    /// The files of the styles that it imports.
    pub css: Vec<String>,
    /// The files of the images and the fonts that it imports.
    pub assets: Vec<String>,
    /// The hash of the file, when the build has `vite-plugin-manifest-sri`.
    pub integrity: Option<String>,
}

pub(crate) type Manifest = BTreeMap<String, ViteChunk>;

struct Cached {
    path: PathBuf,
    modified: Option<SystemTime>,
    manifest: Arc<Manifest>,
}

static CACHE: RwLock<Option<Cached>> = RwLock::new(None);

/// The path of the manifest of a configuration.
pub(crate) fn path(config: &ViteConfig) -> PathBuf {
    match &config.manifest_file {
        Some(file) => full(file),
        None => full(&config.build_directory).join(".vite/manifest.json"),
    }
}

/// Read the manifest once, and again only when its file changes.
pub(crate) fn read(config: &ViteConfig) -> Result<Arc<Manifest>, ViteError> {
    let path = path(config);
    let modified = fs::metadata(&path).and_then(|file| file.modified()).ok();

    if let Some(cached) = &*CACHE.read().unwrap_or_else(PoisonError::into_inner)
        && cached.path == path
        && cached.modified == modified
        && modified.is_some()
    {
        return Ok(cached.manifest.clone());
    }

    let manifest = Arc::new(parse(&path)?);

    *CACHE.write().unwrap_or_else(PoisonError::into_inner) = Some(Cached {
        path,
        modified,
        manifest: manifest.clone(),
    });

    Ok(manifest)
}

fn parse(path: &StdPath) -> Result<Manifest, ViteError> {
    let failed = |reason: String| ViteError::Manifest {
        path: path.display().to_string(),
        reason,
    };
    let text = fs::read(path).map_err(|error| failed(error.to_string()))?;

    serde_json::from_slice(&text).map_err(|error| failed(error.to_string()))
}

pub(crate) fn chunk<'a>(manifest: &'a Manifest, path: &str) -> Result<&'a ViteChunk, ViteError> {
    manifest
        .get(path)
        .ok_or_else(|| ViteError::NotInManifest { path: path.into() })
}

/// The chunks that a chunk imports, each one once, at any depth. The ones that load first
/// come first, so their styles come first too.
pub(crate) fn imported<'a>(manifest: &'a Manifest, chunk: &'a ViteChunk) -> Vec<&'a ViteChunk> {
    fn visit<'a>(
        manifest: &'a Manifest,
        chunk: &'a ViteChunk,
        seen: &mut HashSet<&'a str>,
        found: &mut Vec<&'a ViteChunk>,
    ) {
        for name in &chunk.imports {
            if let Some(import) = manifest.get(name)
                && seen.insert(name)
            {
                visit(manifest, import, seen, found);
                found.push(import);
            }
        }
    }

    let mut found = Vec::new();

    visit(manifest, chunk, &mut HashSet::new(), &mut found);
    found.retain(|each| !std::ptr::eq(*each, chunk));
    found
}

/// The hash of a file, which the manifest has in the chunk of the file.
pub(crate) fn integrity<'a>(manifest: &'a Manifest, file: &str) -> Option<&'a str> {
    manifest
        .values()
        .find(|chunk| chunk.file == file)
        .and_then(|chunk| chunk.integrity.as_deref())
}
