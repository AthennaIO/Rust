//! The guide for who uses Athenna. Each page lives in the folder `guide` of its crate, or in
//! `guide/` when it is about the whole framework. `guide/menu.md` lists them in order, and
//! the crate `athenna` includes them, so `cargo test --doc` compiles their examples.
//!
//! This checks that the three agree, that every link of a page goes somewhere, and that an
//! example which registers something for the whole program runs alone.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::Result;

/// Code that registers something for the whole program, or reads what all of it registered.
/// The examples of one crate share a program, so two of them with the same section would
/// break each other, and a list of the services would have the ones of other examples.
const GLOBAL: [&str; 41] = [
    "#[section(",
    "#[config]",
    "#[provider]",
    "Ioc::check(",
    "Ioc::list(",
    "Ioc::has(",
    "#[command(",
    "Artisan::commands_info(",
    "Artisan::has_command(",
    "CommandLogger::fake(",
    "CommandPrompt::fake(",
    "TestCommand::set_artisan_path(",
    "Artisan::route(",
    "ConsoleKernel::register_exception_handler(",
    // A route is only registered, so the examples may create them. These read all of them.
    "Route::register(",
    "Route::list(",
    "Route::fallback(",
    "Server::session_store(",
    "Route::url(",
    "Route::signed_url(",
    "Route::temporary_signed_url(",
    "Server::listen(",
    "Server::get_routes(",
    "Server::get_swagger",
    "TestRequest::",
    "HttpKernel::register_exception_handler(",
    "#[middleware",
    "#[interceptor",
    "#[terminator",
    "Server::middleware(",
    "Server::intercept(",
    "Server::terminate(",
    // The application: its `main`, its routes, and its boot, which reads all of them.
    "#[athenna::main]",
    "#[routes",
    "Ignite::",
    "Server::aws_lambda(",
    // A function after each query of the whole program.
    "Database::listen(",
    // The clock of the whole program.
    "Clock::travel(",
    "Clock::travel_to(",
    "Clock::freeze(",
    "WebSocket::fake(",
];

pub fn check(root: &Path) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let pages = pages(root)?;
    let menu_path = root.join("guide/menu.md");
    let menu = fs::read_to_string(&menu_path)?;
    let mut in_menu = BTreeSet::new();

    for target in links(&menu) {
        let Some(path) = resolve(&menu_path, &target) else {
            continue;
        };

        if path.exists() {
            in_menu.insert(path);
        } else {
            problems.push(format!(
                "guide/menu.md links to `{target}`, which does not exist."
            ));
        }
    }

    let includes_path = root.join("crates/athenna/src/guide.rs");
    let includes = included(&includes_path)?;
    let mut headings = BTreeMap::new();

    for page in &pages {
        let name = relative(root, page);

        if !in_menu.contains(page) {
            problems.push(format!("{name} is not in guide/menu.md."));
        }

        if !includes.contains(page) {
            problems.push(format!(
                "{name} is not included by crates/athenna/src/guide.rs, so its examples never run."
            ));
        }

        headings.insert(page.clone(), anchors(&fs::read_to_string(page)?));
    }

    for path in &includes {
        if !pages.contains(path) {
            problems.push(format!(
                "crates/athenna/src/guide.rs includes {}, which is not a page of the guide.",
                relative(root, path)
            ));
        }
    }

    for page in &pages {
        let name = relative(root, page);
        let text = fs::read_to_string(page)?;

        problems.extend(
            check_summary(&text)
                .into_iter()
                .map(|problem| format!("{name}: {problem}")),
        );
        problems.extend(
            check_links(page, &text, &headings)
                .into_iter()
                .map(|problem| format!("{name}: {problem}")),
        );
        problems.extend(
            check_examples(&text)
                .into_iter()
                .map(|(line, problem)| format!("{name}:{line} {problem}")),
        );
    }

    Ok(problems)
}

/// Every page: `guide/*.md` but the menu, and `crates/*/guide/*.md`.
fn pages(root: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut folders = vec![root.join("guide")];

    for folder in crate::folders(&root.join("crates"))? {
        folders.push(folder.join("guide"));
    }

    let mut pages = BTreeSet::new();

    for folder in folders.into_iter().filter(|folder| folder.is_dir()) {
        for entry in fs::read_dir(&folder)? {
            let path = entry?.path();

            if path.extension().is_some_and(|extension| extension == "md")
                && path.file_name().is_some_and(|name| name != "menu.md")
            {
                pages.insert(normalize(&path));
            }
        }
    }

    Ok(pages)
}

/// The targets of the links `[text](target)` of a page, out of code blocks.
fn links(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut in_code = false;

    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
        }

        if in_code {
            continue;
        }

        let mut rest = line;

        while let Some(start) = rest.find("](") {
            rest = &rest[start + 2..];

            if let Some(end) = rest.find(')') {
                found.push(rest[..end].to_string());
                rest = &rest[end..];
            }
        }
    }

    found
}

/// The file a link goes to, or `None` for a link out of the repository.
fn resolve(from: &Path, target: &str) -> Option<PathBuf> {
    if target.contains("://") || target.starts_with("mailto:") {
        return None;
    }

    let file = target.split('#').next().unwrap_or_default();

    if file.is_empty() {
        return Some(from.to_path_buf());
    }

    Some(normalize(&from.parent()?.join(file)))
}

fn check_links(
    page: &Path,
    text: &str,
    headings: &BTreeMap<PathBuf, BTreeSet<String>>,
) -> Vec<String> {
    let mut problems = Vec::new();

    for target in links(text) {
        let Some(path) = resolve(page, &target) else {
            continue;
        };

        if !path.exists() {
            problems.push(format!(
                "the link `{target}` goes to a file that does not exist."
            ));
            continue;
        }

        if let Some((_, anchor)) = target.split_once('#')
            && let Some(anchors) = headings.get(&path)
            && !anchors.contains(anchor)
        {
            problems.push(format!(
                "the link `{target}` goes to a heading that does not exist."
            ));
        }
    }

    problems
}

/// The summary under the title, which agents read before the page. The code that it names must
/// be in the page, so it never talks about an API that is gone.
fn check_summary(text: &str) -> Vec<String> {
    let Some((_, rest)) = text.split_once("\n\n> **TL;DR** ") else {
        return vec!["write `> **TL;DR** ...` right under the title.".into()];
    };
    let (summary, page) = rest.split_once("\n\n").unwrap_or((rest, ""));

    summary
        .replace("\n> ", " ")
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|code| {
            !page.contains(
                code.split("...")
                    .next()
                    .unwrap_or(code)
                    .trim_end_matches("()"),
            )
        })
        .map(|code| format!("the TL;DR has `{code}`, which the page does not."))
        .collect()
}

/// The anchors of the headings, as GitHub writes them.
fn anchors(text: &str) -> BTreeSet<String> {
    let mut in_code = false;
    let mut found = BTreeSet::new();

    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
        }

        if !in_code && let Some(title) = line.strip_prefix('#') {
            found.insert(slug(title.trim_start_matches('#')));
        }
    }

    found
}

fn slug(title: &str) -> String {
    title
        .trim()
        .to_lowercase()
        .chars()
        .filter(|letter| letter.is_alphanumeric() || matches!(letter, ' ' | '-' | '_'))
        .map(|letter| if letter == ' ' { '-' } else { letter })
        .collect()
}

/// An example that registers something for the whole program must run alone.
fn check_examples(text: &str) -> Vec<(usize, String)> {
    let mut problems = Vec::new();
    let mut open: Option<(usize, bool)> = None;

    for (index, line) in text.lines().enumerate() {
        let Some(info) = line.trim_start().strip_prefix("```") else {
            if let Some((start, false)) = open
                && let Some(code) = GLOBAL.iter().find(|code| line.contains(*code))
            {
                problems.push((
                    start,
                    format!(
                        "this example has `{code}`: write ```rust standalone_crate, so it does not \
                         share its program with the other examples."
                    ),
                ));
                open = Some((start, true));
            }

            continue;
        };

        open = match open {
            Some(_) => None,
            None => {
                let words: Vec<_> = info.split([',', ' ', '\t']).collect();
                let is_rust = words
                    .iter()
                    .all(|word| !matches!(*word, "text" | "toml" | "shell" | "json" | "ignore"))
                    && words
                        .first()
                        .is_some_and(|word| matches!(*word, "" | "rust"));

                // A block that is not Rust counts as already checked.
                Some((index + 1, !is_rust || words.contains(&"standalone_crate")))
            }
        };
    }

    problems
}

/// The pages that `crates/athenna/src/guide.rs` includes: each text that ends with `.md`.
fn included(path: &Path) -> Result<BTreeSet<PathBuf>> {
    let text = fs::read_to_string(path)?;
    let folder = path.parent().unwrap_or(path);

    Ok(text
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|text| text.ends_with(".md"))
        .map(|page| normalize(&folder.join(page)))
        .collect())
}

/// Without `..` and `.`, so two ways to write a path are the same path.
fn normalize(path: &Path) -> PathBuf {
    let mut parts = PathBuf::new();

    for component in path.components() {
        match component {
            Component::ParentDir => {
                parts.pop();
            }
            Component::CurDir => {}
            other => parts.push(other),
        }
    }

    parts
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(normalize(root))
        .unwrap_or(path)
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{anchors, check_examples, check_summary, links, slug};

    #[test]
    fn finds_the_links_out_of_code() {
        let text = "See [one](a.md#x) and [two](b.md).\n```rust\nlet x = [1](2);\n```";

        assert_eq!(links(text), ["a.md#x", "b.md"]);
    }

    #[test]
    fn a_summary_names_only_code_of_its_page() {
        let page = "# Cache\n\n> **TL;DR** Use `Cache::get()` and\n> `Cache::lock()`.\n\nCache::get(\"a\")";

        assert_eq!(check_summary(page).len(), 1);
        assert_eq!(check_summary("# Cache\n\n## Introduction").len(), 1);
    }

    #[test]
    fn writes_anchors_as_github() {
        assert_eq!(slug(" Reading `#[value]` fields"), "reading-value-fields");
        assert!(anchors("# Title\n```rust\n# hidden\n```\n## Two words").contains("two-words"));
        assert!(!anchors("```rust\n# hidden\n```").contains("hidden"));
    }

    #[test]
    fn an_example_with_a_section_runs_alone() {
        let shared = "```rust\n#[section(\"a\")]\n```";
        let alone = "```rust standalone_crate\n#[section(\"a\")]\n```";
        let toml = "```toml\n#[section(\"a\")]\n```";

        assert_eq!(check_examples(shared).len(), 1);
        assert!(check_examples(alone).is_empty());
        assert!(check_examples(toml).is_empty());
    }
}
