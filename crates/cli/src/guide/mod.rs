//! `athenna guide`: the guide of Athenna, in the version that the project uses.
//!
//! Each package carries its pages, and Cargo already has them in the computer, so the guide
//! needs no internet and never tells about another version.

mod page;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::process::Command as Process;

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;
use serde_json::Value;

pub(crate) use page::Page;

/// The pages of this command, which is not a package of the project. They are in the program,
/// so they are always of its version.
const OWN: [(&str, &str); 4] = [
    ("agents", include_str!("../../guide/agents.md")),
    ("lint", include_str!("../../guide/lint.md")),
    ("map", include_str!("../../guide/map.md")),
    ("review", include_str!("../../guide/review.md")),
];

/// How many sections a search shows.
const FOUND: usize = 15;

/// Read the guide of the version of Athenna that this project uses.
///
/// Without a page, it lists them. A page shows its summary and its sections.
#[command("guide")]
pub struct GuideCommand {
    /// A page, as `http/routing`, or a section of it, as `http/routing#named-routes`.
    #[argument]
    page: Option<String>,

    /// Show the whole page.
    #[opt]
    all: bool,

    /// Show the sections that have all these words.
    #[opt]
    search: Option<String>,
}

impl Command for GuideCommand {
    async fn handle(&mut self) -> Result<()> {
        let pages = pages(&std::env::current_dir()?)?;

        let text = match (&self.search, &self.page) {
            (Some(words), _) => search(&pages, words)?,
            (None, Some(name)) => read(&pages, name, self.all)?,
            (None, None) => list(&pages),
        };

        println!("{}", text.trim_end());
        Ok(())
    }
}

/// The pages of the packages of Athenna that the project uses.
fn pages(folder: &Path) -> Result<Vec<Page>> {
    let output = Process::new("cargo")
        .args(["metadata", "--format-version", "1"])
        .current_dir(folder)
        .output()?;

    if !output.status.success() {
        return Err(wrong(String::from_utf8_lossy(&output.stderr).trim()));
    }

    let metadata: Value = serde_json::from_slice(&output.stdout)?;
    let mut pages = Vec::new();

    for package in metadata["packages"].as_array().into_iter().flatten() {
        let Some(name) = package["name"].as_str() else {
            continue;
        };
        let Some(name) = name.strip_prefix("athenna-") else {
            continue;
        };
        let manifest = Path::new(package["manifest_path"].as_str().unwrap_or_default());

        pages.extend(read_folder(name, &manifest.with_file_name("guide"))?);
    }

    pages.extend(OWN.map(|(file, text)| Page::new("cli", file, text)));
    pages.sort_by(|one, other| one.name.cmp(&other.name));
    pages.dedup_by(|one, other| one.name == other.name);
    Ok(pages)
}

/// The pages of the folder `guide` of a package. Most of the small ones have none.
pub(crate) fn read_folder(package: &str, folder: &Path) -> Result<Vec<Page>> {
    if !folder.is_dir() {
        return Ok(Vec::new());
    }

    let mut pages = Vec::new();

    for entry in std::fs::read_dir(folder)? {
        let path: PathBuf = entry?.path();

        if path.extension().is_none_or(|extension| extension != "md") {
            continue;
        }

        let file = path.file_stem().unwrap_or_default().to_string_lossy();

        pages.push(Page::new(package, &file, &std::fs::read_to_string(&path)?));
    }

    Ok(pages)
}

fn list(pages: &[Page]) -> String {
    let width = pages.iter().map(|page| page.name.len()).max().unwrap_or(0);
    let lines = pages
        .iter()
        .map(|page| format!("{:width$}  {}\n", page.name, page.title()));
    let missing = if pages.iter().all(|page| page.name.starts_with("cli/")) {
        "This project does not use Athenna: add `athenna-framework` to `Cargo.toml` to see the rest."
    } else {
        "A package that is not here is not in the `features` of `Cargo.toml`, or not ready yet."
    };

    format!(
        "{}\nRead one with `athenna guide {}`, or find it with `--search \"words\"`.\n{missing}",
        lines.collect::<String>(),
        pages.first().map_or("cli/agents", |page| &page.name)
    )
}

fn read(pages: &[Page], name: &str, all: bool) -> Result<String> {
    let (name, section) = match name.split_once('#') {
        Some((name, section)) => (name, Some(section)),
        None => (name, None),
    };
    let page = find(pages, name)?;

    match section {
        Some(section) => page.section(section).ok_or_else(|| {
            wrong(&format!(
                "The page `{}` has no section `{section}`. It has:\n{}",
                page.name,
                page.menu()
            ))
        }),
        None if all => Ok(page.text()),
        None => Ok(page.summary()),
    }
}

/// The page with the name. `routing` is enough when only one package has it.
fn find<'a>(pages: &'a [Page], name: &str) -> Result<&'a Page> {
    let short = |page: &&Page| {
        page.name
            .split_once('/')
            .is_some_and(|(_, file)| file == name)
    };

    if let Some(page) = pages.iter().find(|page| page.name == name) {
        return Ok(page);
    }

    match pages.iter().filter(short).collect::<Vec<_>>()[..] {
        [page] => Ok(page),
        [] => Err(wrong(&format!(
            "No page `{name}` in the packages that this project uses. See them with `athenna guide`."
        ))),
        ref many => {
            let names: Vec<_> = many.iter().map(|page| format!("`{}`", page.name)).collect();

            Err(wrong(&format!("Which one: {}?", names.join(" or "))))
        }
    }
}

fn search(pages: &[Page], words: &str) -> Result<String> {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let mut found: Vec<_> = pages.iter().flat_map(|page| page.search(&words)).collect();

    if found.is_empty() || words.is_empty() {
        return Err(wrong("No section has all these words. Try fewer."));
    }

    // The ones with the most words in the title come first.
    found.sort_by_key(|(points, _)| std::cmp::Reverse(*points));

    let more = found.len().saturating_sub(FOUND);
    let lines = found
        .iter()
        .take(FOUND)
        .map(|(_, line)| format!("{line}\n"));
    let mut text = lines.collect::<String>();

    if more > 0 {
        text.push_str(&format!("and {more} more: add a word"));
    }

    Ok(text)
}

fn wrong(message: &str) -> Exception {
    Exception::new(message).code("E_SIMPLE_CLI")
}
