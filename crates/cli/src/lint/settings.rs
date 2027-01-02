//! The settings of the lint, from `Cargo.toml`, and the packages it reads.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use athenna_common::prelude::*;
use serde::Deserialize;
use serde_json::Value;

use super::finding::Rule;
use super::language::Language;
use crate::agents;

/// `[package.metadata.athenna.lint]`, or `[workspace.metadata.athenna.lint]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    /// The only language of the project: `en`, `pt` or `es`.
    pub(crate) language: Language,
    /// Words of the business that are right in any language, as `pix`.
    pub(crate) glossary: BTreeSet<String>,
    pub(crate) file_lines: usize,
    /// The most lines of a function, whatever it does.
    pub(crate) function_lines: usize,
    /// A function with more lines than `busy_lines` and more decisions than `busy_decisions`
    /// is one to look at.
    pub(crate) busy_lines: usize,
    pub(crate) busy_decisions: usize,
    pub(crate) comment_lines: usize,
    /// The lines of a `///`, without its examples.
    pub(crate) doc_lines: usize,
    pub(crate) arguments: usize,
    pub(crate) nesting: usize,
    /// The rules that are off.
    pub(crate) off: Vec<String>,
    /// Folders that the lint does not read, from the root.
    pub(crate) exclude: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::En,
            glossary: BTreeSet::new(),
            file_lines: 400,
            function_lines: 200,
            busy_lines: 50,
            busy_decisions: 10,
            comment_lines: 3,
            doc_lines: 5,
            arguments: 5,
            nesting: 3,
            off: Vec::new(),
            exclude: Vec::new(),
        }
    }
}

impl Settings {
    pub(crate) fn is_on(&self, rule: Rule) -> bool {
        !self.off.iter().any(|name| name == rule.name())
    }

    fn read(value: Value) -> Result<Self> {
        let settings: Self = serde_json::from_value(value).map_err(|error| {
            wrong(&format!(
                "the settings of the lint in `Cargo.toml` are wrong: {error}"
            ))
        })?;

        match settings
            .off
            .iter()
            .find(|name| Rule::from_name(name).is_none())
        {
            Some(name) => Err(wrong(&format!(
                "the lint has no rule `{name}`, written in `off`"
            ))),
            None => Ok(settings),
        }
    }
}

/// A package of the workspace.
pub(crate) struct Package {
    pub(crate) name: String,
    pub(crate) folder: PathBuf,
}

/// The project that Cargo finds in a folder.
pub(crate) struct Project {
    pub(crate) root: PathBuf,
    pub(crate) packages: Vec<Package>,
    /// Whether a package has a library, whose docs may have examples.
    pub(crate) has_library: bool,
    pub(crate) settings: Settings,
    pub(crate) agents: agents::Settings,
}

impl Project {
    /// Ask Cargo for the packages and the settings. It compiles nothing.
    pub(crate) fn find(folder: &Path) -> Result<Self> {
        let output = Command::new("cargo")
            .args(["metadata", "--no-deps", "--format-version", "1"])
            .current_dir(folder)
            .output()?;

        if !output.status.success() {
            return Err(wrong(String::from_utf8_lossy(&output.stderr).trim()));
        }

        let metadata: Value = serde_json::from_slice(&output.stdout)?;
        let root = PathBuf::from(metadata["workspace_root"].as_str().unwrap_or_default());
        let packages = metadata["packages"].as_array().cloned().unwrap_or_default();
        let settings = |name: &str| {
            std::iter::once(&metadata["metadata"])
                .chain(packages.iter().map(|package| &package["metadata"]))
                .map(|metadata| &metadata["athenna"][name])
                .find(|table| table.is_object())
                .cloned()
        };

        Ok(Self {
            settings: settings("lint").map_or_else(|| Ok(Settings::default()), Settings::read)?,
            agents: settings("agents")
                .map_or_else(|| Ok(agents::Settings::default()), agents::Settings::read)?,
            packages: packages
                .iter()
                .filter_map(|package| read_package(package, &root))
                .collect(),
            has_library: packages.iter().any(has_library),
            root,
        })
    }
}

fn read_package(package: &Value, root: &Path) -> Option<Package> {
    let folder = Path::new(package["manifest_path"].as_str()?).parent()?;

    let name = package["name"].as_str()?.to_string();

    folder.starts_with(root).then(|| Package {
        name,
        folder: folder.to_path_buf(),
    })
}

fn has_library(package: &Value) -> bool {
    let targets = package["targets"].as_array().into_iter().flatten();

    targets
        .flat_map(|target| target["kind"].as_array().into_iter().flatten())
        .any(|kind| kind == "lib")
}

fn wrong(message: &str) -> Exception {
    Exception::new(message).code("E_LINT")
}
