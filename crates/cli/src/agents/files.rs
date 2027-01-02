//! Writes the files, without losing what somebody changed.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use athenna_common::prelude::*;
use sha2::{Digest, Sha256};

use super::reader;

const START: &str = "<!-- athenna:start: written by `athenna agents`, which replaces it -->";
const END: &str = "<!-- athenna:end -->";
const SKILLS: &str = ".agents/skills";
const RECORD: &str = ".agents/athenna.json";

/// What happened to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Written,
    Deleted,
    /// Somebody changed it, so it stays as it is.
    Kept,
}

pub(super) struct Files {
    root: PathBuf,
    force: bool,
    /// The files of the last run, with the SHA-256 of what was written.
    before: BTreeMap<String, String>,
    now: BTreeMap<String, String>,
    changes: Vec<(String, Change)>,
}

impl Files {
    pub(super) fn open(root: &Path, force: bool) -> Result<Self> {
        let before = match read(&root.join(RECORD))? {
            Some(text) => serde_json::from_str(&text)
                .map_err(|error| wrong(&format!("`{RECORD}` is not valid: {error}")))?,
            None => BTreeMap::new(),
        };

        Ok(Self {
            root: root.canonicalize()?,
            force,
            before,
            now: BTreeMap::new(),
            changes: Vec::new(),
        })
    }

    /// Write the block of `AGENTS.md`, and nothing outside of it.
    pub(super) fn write_rules(&mut self, rules: &str) -> Result<()> {
        let path = "AGENTS.md";
        let text = read(&self.root.join(path))?.unwrap_or_default();
        let new = with_block(&text, rules)?;

        if new != text {
            self.write(path, &new)?;
            self.changes.push((path.to_string(), Change::Written));
        }

        Ok(())
    }

    /// Write the helpers of each tool. It comes before the skills, which delete the old files.
    pub(super) fn write_readers(&mut self, files: &[(&str, String)]) -> Result<()> {
        for (path, text) in files {
            self.write_file(path, text)?;
        }

        Ok(())
    }

    /// Write each file of the skills, as `athenna-testing/SKILL.md`, and link the folders.
    pub(super) fn write_skills(&mut self, skills: &[(&str, &str)]) -> Result<()> {
        for (path, text) in skills {
            self.write_file(&format!("{SKILLS}/{path}"), text)?;
        }

        self.delete_old()?;

        let mut names: Vec<&str> = skills
            .iter()
            .filter_map(|(path, _)| path.split('/').next())
            .collect();

        names.dedup();

        for name in names {
            self.link(name)?;
        }

        Ok(())
    }

    /// Write what the next run needs to know, and return what changed.
    pub(super) fn close(self) -> Result<Vec<(String, Change)>> {
        let record = format!("{}\n", serde_json::to_string_pretty(&self.now)?);

        if read(&self.root.join(RECORD))?.as_ref() != Some(&record) {
            self.write(RECORD, &record)?;
        }

        Ok(self.changes)
    }

    fn write_file(&mut self, path: &str, text: &str) -> Result<()> {
        let current = read(&self.root.join(path))?;

        if current.as_deref().map(sha256) == Some(sha256(text)) {
            self.now.insert(path.to_string(), sha256(text));

            return Ok(());
        }

        if let Some(current) = current
            && !self.force
            && self.before.get(path) != Some(&sha256(&current))
        {
            // The old SHA-256 stays, so the file counts as changed in the next run too.
            let old = self.before.get(path).cloned().unwrap_or_default();

            self.now.insert(path.to_string(), old);
            self.changes.push((path.to_string(), Change::Kept));

            return Ok(());
        }

        self.write(path, text)?;
        self.now.insert(path.to_string(), sha256(text));
        self.changes.push((path.to_string(), Change::Written));
        Ok(())
    }

    /// Delete the files that an older version wrote and this one does not have.
    fn delete_old(&mut self) -> Result<()> {
        let old: Vec<_> = self
            .before
            .iter()
            .filter(|(path, _)| !self.now.contains_key(*path))
            .map(|(path, hash)| (path.clone(), hash.clone()))
            .collect();

        for (path, hash) in old {
            // The record is a file of the project, so it may say anything.
            let is_ours = path.starts_with(&format!("{SKILLS}/athenna-"))
                || reader::PATHS.contains(&path.as_str());

            if !is_ours || !is_inside(&path) {
                continue;
            }

            let Some(text) = read(&self.root.join(&path))? else {
                continue;
            };

            if sha256(&text) != hash && !self.force {
                continue;
            }

            let target = self.safe(&path)?;

            fs::remove_file(&target)?;
            self.changes.push((path, Change::Deleted));

            if let Some(folder) = target.parent() {
                // It fails when the folder still has files, which is right.
                fs::remove_dir(folder).ok();
            }
        }

        Ok(())
    }

    /// Make the skill show up in `.claude/skills`, the only folder that Claude Code reads.
    fn link(&mut self, name: &str) -> Result<()> {
        let path = format!(".claude/skills/{name}");
        let link = self.root.join(&path);

        if link.symlink_metadata().is_ok() {
            let skill = self.root.join(SKILLS).join(name).canonicalize()?;

            if link.canonicalize().ok() != Some(skill) {
                self.changes.push((path, Change::Kept));
            }

            return Ok(());
        }

        let target = self.safe(&path)?;

        symlink(&Path::new("../..").join(SKILLS).join(name), &target)?;
        self.changes.push((path, Change::Written));
        Ok(())
    }

    fn write(&self, path: &str, text: &str) -> Result<()> {
        fs::write(self.safe(path)?, text)?;
        Ok(())
    }

    /// The path in the disk, with its folder created. A link of the project that points out
    /// of it is refused.
    fn safe(&self, path: &str) -> Result<PathBuf> {
        let target = self.root.join(path);
        let outside = || wrong(&format!("`{path}` goes out of the project through a link"));
        let parent = target.parent().unwrap_or(&self.root);
        let existing = parent.ancestors().find(|folder| folder.exists());

        if !existing
            .unwrap_or(&self.root)
            .canonicalize()?
            .starts_with(&self.root)
        {
            return Err(outside());
        }

        fs::create_dir_all(parent)?;

        if target.symlink_metadata().is_ok() {
            let real = target.canonicalize().map_err(|_| outside())?;

            if !real.starts_with(&self.root) {
                return Err(outside());
            }
        }

        Ok(target)
    }
}

/// Whether Claude Code reads a `CLAUDE.md` that does not import `AGENTS.md`. Without a
/// `CLAUDE.md`, it reads `AGENTS.md` itself.
pub(super) fn claude_ignores_rules(root: &Path) -> bool {
    let files = ["CLAUDE.md", ".claude/CLAUDE.md"].map(|path| root.join(path));
    let mut texts = files
        .iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .peekable();

    texts.peek().is_some() && !texts.any(|text| text.contains("AGENTS.md") || text.contains(START))
}

/// The text with the block in the place of the old one, or at the end.
pub(super) fn with_block(text: &str, rules: &str) -> Result<String> {
    let block = format!("{START}\n{}\n{END}", rules.trim());

    match (text.find(START), text.find(END)) {
        (Some(start), Some(end)) if start < end => Ok(format!(
            "{}{block}{}",
            &text[..start],
            &text[end + END.len()..]
        )),
        (None, None) if text.trim().is_empty() => Ok(format!("{block}\n")),
        (None, None) => Ok(format!("{}\n\n{block}\n", text.trim_end())),
        _ => Err(wrong(
            "`AGENTS.md` has only one of the two marks of Athenna: delete it and run again",
        )),
    }
}

fn is_inside(path: &str) -> bool {
    Path::new(path)
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
}

fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Git may write the lines of Windows, which is not a change.
fn sha256(text: &str) -> String {
    let hash = Sha256::digest(text.replace("\r\n", "\n"));

    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(unix)]
fn symlink(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(from, to)
}

#[cfg(windows)]
fn symlink(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(from, to)
}

fn wrong(message: &str) -> Exception {
    Exception::new(message).code("E_SIMPLE_CLI")
}
