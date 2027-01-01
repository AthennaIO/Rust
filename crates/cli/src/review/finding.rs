//! What the reviewers found, and what is left after checking it.

use std::path::{Component, Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::pull::Comment;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Level {
    Important,
    Small,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Finding {
    pub(super) file: String,
    pub(super) line: usize,
    /// The text of the line, which proves that the reviewer read it.
    pub(super) code: String,
    pub(super) level: Level,
    /// The one of the reviewer that found it, as `--only` calls it.
    #[serde(default)]
    pub(super) subject: String,
    pub(super) problem: String,
    pub(super) effect: String,
    pub(super) fix: String,
}

/// A finding that the last reviewer refused, with its reason, so a person may disagree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct LeftOut {
    #[serde(flatten)]
    pub(super) finding: Finding,
    pub(super) why: String,
}

/// What to do with a comment of the pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Verdict {
    Fix,
    Ask,
    Disagree,
    Done,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct Reply {
    pub(super) verdict: Verdict,
    pub(super) author: String,
    pub(super) url: String,
    pub(super) file: String,
    pub(super) line: u64,
    pub(super) why: String,
    pub(super) todo: String,
}

#[derive(Deserialize)]
struct Check {
    id: usize,
    real: bool,
    important: bool,
    why: String,
}

#[derive(Deserialize)]
struct CommentAnswer {
    id: usize,
    verdict: Verdict,
    file: String,
    line: u64,
    why: String,
    todo: String,
}

/// The findings about a line that exists, and how many were not.
pub(super) fn read(root: &Path, answer: &Value) -> Result<(Vec<Finding>, usize), String> {
    let list: Vec<Finding> = serde_json::from_value(answer["findings"].clone())
        .map_err(|error| format!("its answer is not valid: {error}"))?;
    let total = list.len();
    let found: Vec<_> = list
        .into_iter()
        .filter_map(|finding| place(root, finding))
        .collect();
    let lost = total - found.len();

    Ok((found, lost))
}

/// Put the finding in the line that has its code. An agent often misses by some lines.
fn place(root: &Path, mut finding: Finding) -> Option<Finding> {
    (finding.file, finding.line) = locate(root, &finding.file, finding.line, &finding.code)?;
    Some(finding)
}

/// The path from the root and the line that has the code, the closest to the one given.
pub(super) fn locate(root: &Path, file: &str, near: usize, code: &str) -> Option<(String, usize)> {
    let path = Path::new(file);
    let path = path.strip_prefix(root).unwrap_or(path).to_path_buf();

    if !path
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }

    let text = std::fs::read_to_string(root.join(&path)).ok()?;
    let code = code.lines().map(str::trim).find(|line| !line.is_empty())?;
    let line = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.trim() == code)
        .map(|(index, _)| index + 1)
        .min_by_key(|line| line.abs_diff(near))?;

    Some((path.display().to_string(), line))
}

/// Separate what the last reviewer confirmed from what it refused. A finding without an
/// answer stays.
pub(super) fn confirm(
    findings: Vec<Finding>,
    answer: &Value,
) -> Result<(Vec<Finding>, Vec<LeftOut>), String> {
    let mut checks: Vec<Check> = serde_json::from_value(answer["answers"].clone())
        .map_err(|error| format!("its answer is not valid: {error}"))?;
    let mut kept = Vec::new();
    let mut left_out = Vec::new();

    for (id, mut finding) in findings.into_iter().enumerate() {
        let index = checks.iter().position(|check| check.id == id);

        match index.map(|index| checks.swap_remove(index)) {
            Some(check) if !check.real => left_out.push(LeftOut {
                finding,
                why: check.why,
            }),
            Some(check) => {
                finding.level = if check.important {
                    Level::Important
                } else {
                    Level::Small
                };
                kept.push(finding);
            }
            None => kept.push(finding),
        }
    }

    sort(&mut kept);
    Ok((kept, left_out))
}

pub(super) fn sort(findings: &mut [Finding]) {
    findings.sort_by(|one, other| {
        (one.level, &one.file, one.line).cmp(&(other.level, &other.file, other.line))
    });
}

/// The answer for each comment, and the ones that the reviewer forgot.
pub(super) fn replies<'a>(
    comments: &'a [Comment],
    answer: &Value,
) -> Result<(Vec<Reply>, Vec<&'a Comment>), String> {
    let answers: Vec<CommentAnswer> = serde_json::from_value(answer["answers"].clone())
        .map_err(|error| format!("its answer is not valid: {error}"))?;
    let mut replies = Vec::new();
    let mut forgotten = Vec::new();

    for (id, comment) in comments.iter().enumerate() {
        match answers.iter().find(|answer| answer.id == id) {
            Some(answer) => replies.push(Reply {
                verdict: answer.verdict,
                author: comment.author.clone(),
                url: comment.url.clone(),
                file: answer.file.clone(),
                line: answer.line,
                why: answer.why.clone(),
                todo: answer.todo.clone(),
            }),
            None => forgotten.push(comment),
        }
    }

    replies.sort_by_key(|reply| reply.verdict);
    Ok((replies, forgotten))
}
