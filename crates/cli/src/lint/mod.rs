//! The lint of Athenna: what makes the code hard to read for a person, and what the compiler
//! and clippy do not see. It only reads the files, so it takes no compilation.

mod allow;
mod baseline;
mod command;
mod comments;
mod finding;
mod functions;
mod language;
mod place;
mod report;
mod settings;
mod size;
mod slop;
mod source;
#[cfg(test)]
mod tests;
mod words;

use std::fs;
use std::path::{Path, PathBuf};

use athenna_common::prelude::*;

use allow::Allowed;
pub use command::LintCommand;
use finding::{Finding, Rule};
pub(crate) use settings::Project;
use settings::Settings;
pub(crate) use source::Source;

/// The folders of a package that have code.
const FOLDERS: [&str; 4] = ["src", "tests", "examples", "benches"];

/// The findings of one file.
#[derive(Default)]
struct Findings {
    file: String,
    list: Vec<Finding>,
}

impl Findings {
    fn add(&mut self, rule: Rule, line: usize, message: String) {
        self.list.push(Finding {
            rule,
            file: self.file.clone(),
            line,
            message,
        });
    }
}

/// Read every file of the project and run the rules that are on.
fn run(project: &Project) -> Result<Vec<Finding>> {
    let sources = read(project)?;
    let mut findings = slop::repeated(&sources);

    for source in &sources {
        findings.extend(check(source, &project.settings));
    }

    findings.retain(|finding| project.settings.is_on(finding.rule));
    findings.sort_by(|a, b| (a.rule, &a.file, a.line).cmp(&(b.rule, &b.file, b.line)));

    Ok(findings)
}

fn check(source: &Source, settings: &Settings) -> Vec<Finding> {
    let mut findings = Findings {
        file: source.path.clone(),
        list: Vec::new(),
    };

    size::check(source, settings, &mut findings);
    comments::check(source, settings, &mut findings);
    language::check(source, settings, &mut findings);
    place::check(source, &mut findings);
    slop::check(source, &mut findings);
    allow::check(source, &mut findings);

    let allowed = Allowed::of(source);

    findings.list.retain(|finding| !allowed.has(finding));
    findings.list
}

fn read(project: &Project) -> Result<Vec<Source>> {
    let mut paths = Vec::new();

    for package in &project.packages {
        for folder in FOLDERS {
            collect(&package.folder.join(folder), &mut paths)?;
        }
    }

    paths.sort();
    paths.dedup();

    let mut sources = Vec::new();

    for path in paths {
        let name = relative(&path, &project.root);

        if project
            .settings
            .exclude
            .iter()
            .any(|folder| name.starts_with(folder.as_str()))
        {
            continue;
        }

        let source = Source::parse(name.clone(), &fs::read_to_string(&path)?).map_err(|error| {
            Exception::new(format!("{name} is not valid Rust: {error}")).code("E_LINT")
        })?;

        sources.push(source);
    }

    Ok(sources)
}

/// Add the `.rs` files of a folder and of the folders inside it.
pub(crate) fn collect(folder: &Path, paths: &mut Vec<PathBuf>) -> Result<()> {
    if !folder.is_dir() {
        return Ok(());
    }

    for entry in fs::read_dir(folder)? {
        let path = entry?.path();

        if path.is_dir() {
            collect(&path, paths)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            paths.push(path);
        }
    }

    Ok(())
}

/// The path from the root, with `/` in every system.
pub(crate) fn relative(path: &Path, root: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();

    parts.join("/")
}
