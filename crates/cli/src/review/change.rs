//! What is under review: the difference between the files of now and the base.

use std::path::Path;
use std::process::Command;

use athenna_common::prelude::*;

use super::secret;

/// Files that programs write, and that tell nothing to a reviewer.
const GENERATED: [&str; 6] = [
    "Cargo.lock",
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "lint_baseline.json",
];
/// The largest difference that goes in a prompt. The reviewers open the other files.
const SHOWN: usize = 150_000;
/// From here on, a person does not review well, and neither does an agent.
const LARGE: usize = 400;

pub(super) struct Change {
    /// The name of the base, as `origin/main`.
    pub(super) base: String,
    pub(super) files: Vec<String>,
    pub(super) lines: usize,
    /// The difference, in the format of Git.
    pub(super) text: String,
    /// What a person should look at, found without an AI.
    pub(super) notes: Vec<String>,
    /// The file and the line of each key or password that the change adds.
    pub(super) secrets: Vec<(String, usize)>,
}

impl Change {
    /// Everything that changed since the branch left the base, also without a commit.
    pub(super) fn read(root: &Path, base: Option<&str>) -> Result<Self> {
        let (base, commit) = find_base(root, base)?;
        let mut parts = split(&git(
            root,
            &[
                "diff",
                "--relative",
                "--no-ext-diff",
                "--no-color",
                "-U5",
                &commit,
                "--",
                ".",
            ],
        )?);

        for path in git(root, &["ls-files", "-z", "--others", "--exclude-standard"])?.split('\0') {
            parts.extend(new_file(root, path));
        }

        Ok(Self::of_parts(base, parts))
    }

    /// These files as they are now, whole.
    pub(super) fn whole<'a>(root: &Path, paths: impl Iterator<Item = &'a str>) -> Self {
        let mut parts: Vec<Part> = Vec::new();

        for path in paths {
            if !parts.iter().any(|part| part.path == path) {
                parts.extend(new_file(root, path));
            }
        }

        Self::of_parts(String::new(), parts)
    }

    fn of_parts(base: String, mut parts: Vec<Part>) -> Self {
        let notes = notes(&parts);
        let secrets = parts.iter_mut().flat_map(Part::hide_secrets).collect();

        parts.retain(|part| !is_hidden(&part.path));

        let lines = parts.iter().map(Part::lines).sum();
        let mut text = String::new();
        let mut left = Vec::new();

        for part in &parts {
            if text.len() + part.text.len() > SHOWN {
                left.push(part.path.as_str());
            } else {
                text.push_str(&part.text);
            }
        }

        if !left.is_empty() {
            text.push_str(&format!(
                "\nThese files are part of it too, and are too large to show. Open them: {}\n",
                left.join(", ")
            ));
        }

        Self {
            base,
            files: parts.iter().map(|part| part.path.clone()).collect(),
            lines,
            text,
            notes,
            secrets,
        }
    }

    pub(super) fn is_large(&self) -> bool {
        self.lines > LARGE
    }

    /// Whether it has more than texts.
    pub(super) fn has_code(&self) -> bool {
        let is_text = |file: &String| file.ends_with(".md") || file.ends_with(".txt");

        !self.files.iter().all(is_text)
    }
}

/// The difference of one file.
struct Part {
    path: String,
    text: String,
}

impl Part {
    fn added(&self) -> impl Iterator<Item = &str> {
        let lines = self.text.lines().filter(|line| !line.starts_with("+++"));

        lines.filter_map(|line| line.strip_prefix('+'))
    }

    /// Hide the secrets from the reviewers, and return the lines that add one.
    fn hide_secrets(&mut self) -> Vec<(String, usize)> {
        let mut found = Vec::new();
        let mut shown = String::new();
        let mut number = 1;
        let mut in_key = false;

        for line in self.text.lines() {
            if let Some(start) = line.strip_prefix("@@ ").and_then(first_line) {
                number = start;
            }

            let hidden = secret::hide(line);
            let is_key = in_key || hidden.is_some();
            let is_content = line.starts_with([' ', '+']) && !line.starts_with("+++ ");

            if hidden.is_some() && line.starts_with('+') {
                found.push((self.path.clone(), number));
            }

            match hidden {
                Some(hidden) => shown.push_str(&hidden),
                None if is_key => shown.push_str(&line[..line.len().min(1)]),
                None => shown.push_str(line),
            }

            // The text of a private key goes on until its end.
            in_key = (in_key || line.contains("-----BEGIN") && line.contains("PRIVATE KEY"))
                && !line.contains("-----END");
            shown.push('\n');
            number += usize::from(is_content);
        }

        self.text = shown;
        found
    }

    fn lines(&self) -> usize {
        let removed = |line: &&str| line.starts_with('-') && !line.starts_with("---");

        self.added().count() + self.text.lines().filter(removed).count()
    }
}

/// The first line of now, in `-10,5 +12,7 @@`.
fn first_line(header: &str) -> Option<usize> {
    let (_, rest) = header.split_once('+')?;

    rest.split([',', ' ']).next()?.parse().ok()
}

/// The name of the base and the commit where the branch left it.
fn find_base(root: &Path, base: Option<&str>) -> Result<(String, String)> {
    let leave = |name: &str| git(root, &["merge-base", "HEAD", name]).ok();

    if let Some(name) = base {
        // A name that starts with `-` would be an option of Git.
        let commit = (!name.starts_with('-')).then(|| leave(name)).flatten();

        return commit
            .map(|commit| (name.to_string(), commit.trim().to_string()))
            .ok_or_else(|| wrong(&format!("Git does not know the base `{name}`.")));
    }

    let default = git(root, &["rev-parse", "--abbrev-ref", "origin/HEAD"]).unwrap_or_default();

    for name in [
        default.trim(),
        "origin/main",
        "origin/master",
        "main",
        "master",
    ] {
        if !name.is_empty()
            && name != "origin/HEAD"
            && let Some(commit) = leave(name)
        {
            return Ok((name.to_string(), commit.trim().to_string()));
        }
    }

    Ok(("the last commit".to_string(), "HEAD".to_string()))
}

/// The lines of now that a difference shows, which are the ones that GitHub takes a comment in.
pub(super) fn shown_lines(text: &str) -> Vec<usize> {
    let mut lines = Vec::new();
    let mut number = 0;

    for line in text.lines() {
        if let Some(start) = line.strip_prefix("@@ ").and_then(first_line) {
            number = start;
        } else if line.starts_with([' ', '+']) {
            lines.push(number);
            number += 1;
        }
    }

    lines
}

/// One part for each file of a difference.
fn split(text: &str) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();

    for line in text.split_inclusive('\n') {
        if let Some(names) = line.strip_prefix("diff --git ") {
            // `a/src/old.rs b/src/new.rs`: the last one is the name of now.
            let path = names.rsplit_once(" b/").map_or(names, |(_, path)| path);

            parts.push(Part {
                path: path.trim_end().trim_end_matches('"').to_string(),
                text: String::new(),
            });
        }

        if let Some(part) = parts.last_mut() {
            part.text.push_str(line);
        }
    }

    parts
}

/// A file that Git does not know yet, as if it had been added.
fn new_file(root: &Path, path: &str) -> Option<Part> {
    if path.is_empty() || is_hidden(path) {
        return None;
    }

    let file = root.join(path);

    // A link may point out of the project.
    if !file.symlink_metadata().ok()?.is_file() {
        return None;
    }

    // A file that is not text, as an image, is left out.
    let text = std::fs::read_to_string(file).ok()?;
    let lines = text.lines().map(|line| format!("+{line}\n"));

    Some(Part {
        path: path.to_string(),
        text: format!(
            "diff --git a/{path} b/{path}\nnew file\n--- /dev/null\n+++ b/{path}\n{}",
            lines.collect::<String>()
        ),
    })
}

/// Generated files, and the ones that usually have secrets.
fn is_hidden(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let is_env = name == ".env" || name.starts_with(".env.");

    GENERATED.contains(&name)
        || (is_env && !name.ends_with(".example"))
        || name.ends_with(".pem")
        || name.ends_with(".key")
}

/// What makes a check weaker, which nobody should miss.
fn notes(parts: &[Part]) -> Vec<String> {
    let mut notes = Vec::new();

    for part in parts {
        let path = &part.path;

        if path.ends_with("lint_baseline.json") && part.added().next().is_some() {
            notes.push(format!("{path} accepts other problems of the lint"));
        }

        if path.ends_with("Cargo.toml") && part.text.contains("athenna.lint]") {
            notes.push(format!("{path} may change the limits of the lint"));
        }

        for (text, what) in [
            ("athenna-allow ", "turns a rule of the lint off"),
            ("#[allow(", "turns a rule of Rust off"),
            ("#[ignore", "turns a test off"),
        ] {
            let count = part
                .added()
                .filter(|line| {
                    line.trim_start()
                        .trim_start_matches("// ")
                        .starts_with(text)
                })
                .count();

            if count > 0 && path.ends_with(".rs") {
                notes.push(format!("{path} {what}, {count} time(s)"));
            }
        }
    }

    notes
}

pub(super) fn git(root: &Path, arguments: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .output()
        .map_err(|error| wrong(&format!("Git did not run: {error}")))?;

    if !output.status.success() {
        return Err(wrong(String::from_utf8_lossy(&output.stderr).trim()));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn wrong(message: &str) -> Exception {
    Exception::new(message).code("E_SIMPLE_CLI")
}
