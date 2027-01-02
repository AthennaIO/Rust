//! `athenna ai:review --post`: writes the findings in the pull request, as a colleague says them.
//!
//! An agent writes the texts, and the person reads and chooses them before anything leaves
//! the computer. It goes as one review, which never approves and never blocks.

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::io::IsTerminal;
use std::path::Path;

use athenna_artisan::{Choice, CommandPrompt};
use athenna_common::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use super::change::{self, Change};
use super::finding::{Finding, Level};
use super::focus::{self, Context};
use super::pull::Pull;
use super::report::Review;
use super::reviewer::Reviewer;
use super::secret;

/// What the agent wrote.
#[derive(Deserialize)]
pub(super) struct Texts {
    opening: String,
    note: String,
    comments: Vec<Text>,
}

#[derive(Deserialize)]
struct Text {
    id: usize,
    text: String,
    already_said: bool,
    is_security: bool,
    has_secret: bool,
}

/// A comment ready for the person to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Draft {
    pub(super) file: String,
    pub(super) line: usize,
    pub(super) text: String,
    /// Chosen before the person touches the list.
    pub(super) is_chosen: bool,
    /// Everybody would read how to attack it, before it is fixed.
    pub(super) is_exposed: bool,
}

/// What does not go to the pull request, and why.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Held {
    pub(super) said: usize,
    pub(super) secrets: usize,
    pub(super) without_text: usize,
}

/// Fail before the review costs something, when its result could not be written.
pub(super) fn check(root: &Path, pull: &Result<Pull, String>) -> Result<()> {
    let pull = pull
        .as_ref()
        .map_err(|reason| wrong(&format!("There is no pull request to write in: {reason}")))?;

    if !pull.is_open {
        return Err(wrong("This pull request is closed."));
    }

    let is_clean = change::git(root, &["status", "--porcelain"])?.is_empty();
    let head = change::git(root, &["rev-parse", "HEAD"])?;

    if !is_clean || head.trim() != pull.head {
        return Err(wrong(
            "The pull request does not have the same code as this computer. Commit and push, or \
             pull, and run it again.",
        ));
    }

    if !std::io::stdin().is_terminal() {
        return Err(wrong(
            "A person has to read the comments before they are written. Run `athenna ai:review \
             --post` in a terminal.",
        ));
    }

    Ok(())
}

pub(super) async fn run(
    prompt: &CommandPrompt,
    reviewer: &Reviewer,
    review: &Review,
    context: &Context<'_>,
    pull: &Pull,
) -> Result<()> {
    if review.findings.is_empty() {
        println!("\nThere is nothing to write in the pull request.");

        return Ok(());
    }

    let answer = reviewer
        .ask(
            &focus::write_prompt(&review.findings, pull, context),
            &focus::write_schema(),
        )
        .await
        .map_err(|error| wrong(&format!("The comments were not written: {error}")))?;
    let texts: Texts = serde_json::from_value(answer.value)
        .map_err(|error| wrong(&format!("The answer of the agent is not valid: {error}")))?;
    let (drafts, held) = drafts(
        &review.findings,
        &texts,
        context.change,
        pull.is_public(context.root),
    );

    println!("\n{}", shown(&drafts, &held));

    if answer.dollars > 0.0 {
        println!("Cost of the texts: about $ {:.2}.", answer.dollars);
    }

    if drafts.is_empty() {
        return Ok(());
    }

    let choices = drafts.iter().enumerate().map(|(index, draft)| {
        let choice = Choice::new(label(draft)).value(index);

        if draft.is_chosen {
            choice.checked()
        } else {
            choice
        }
    });
    let chosen = prompt
        .checkbox("Which ones do you want to write?", choices)
        .await?;

    if chosen.is_empty() {
        println!("Nothing was written.");

        return Ok(());
    }

    let chosen: Vec<&Draft> = chosen.iter().map(|index| &drafts[*index]).collect();
    let lines = pull.lines(context.root).map_err(|error| wrong(&error))?;
    let body = body(&texts, &chosen, &lines, &pull.head);
    let name = pull.reader(context.root).map_err(|error| wrong(&error))?;

    println!("\n{}\n", body["body"].as_str().unwrap_or_default());

    let question = format!(
        "Write {} comment(s) in {}, as {name}?",
        chosen.len(),
        pull.url
    );

    if !prompt.confirm(question).default(false).await? {
        println!("Nothing was written.");

        return Ok(());
    }

    let url = pull.write(context.root, &body).map_err(|error| {
        wrong(&format!(
            "GitHub refused it, and nothing was written: {error}"
        ))
    })?;

    println!("Written: {url}");
    Ok(())
}

/// The comments that may go, in the order of the findings.
pub(super) fn drafts(
    findings: &[Finding],
    texts: &Texts,
    change: &Change,
    is_public: bool,
) -> (Vec<Draft>, Held) {
    let mut drafts = Vec::new();
    let mut held = Held::default();

    for (id, finding) in findings.iter().enumerate() {
        let is_secret = change
            .secrets
            .iter()
            .any(|(file, line)| *file == finding.file && *line == finding.line);
        let Some(text) = texts.comments.iter().find(|text| text.id == id) else {
            if is_secret {
                held.secrets += 1;
            } else {
                held.without_text += 1;
            }

            continue;
        };

        if is_secret || text.has_secret || has_secret(&text.text) {
            held.secrets += 1;
        } else if text.already_said {
            held.said += 1;
        } else if text.text.trim().is_empty() {
            held.without_text += 1;
        } else {
            let is_exposed = is_public && (text.is_security || finding.subject == "security");

            drafts.push(Draft {
                file: finding.file.clone(),
                line: finding.line,
                text: text.text.trim().to_string(),
                is_chosen: finding.level == Level::Important && !is_exposed,
                is_exposed,
            });
        }
    }

    (drafts, held)
}

fn has_secret(text: &str) -> bool {
    text.lines().any(|line| secret::hide(line).is_some())
}

fn label(draft: &Draft) -> String {
    let start: String = draft.text.chars().take(40).collect();
    let start = start.lines().next().unwrap_or_default();
    let warning = if draft.is_exposed {
        "  (security, in a public repository)"
    } else {
        ""
    };

    format!("{}:{}  {start}...{warning}", draft.file, draft.line)
}

pub(super) fn shown(drafts: &[Draft], held: &Held) -> String {
    let mut text = String::new();

    if !drafts.is_empty() {
        text.push_str("THE COMMENTS\n");
    }

    for draft in drafts {
        text.push_str(&format!("\n{}:{}\n", draft.file, draft.line));
        text.extend(draft.text.lines().map(|line| format!("  {line}\n")));
    }

    for (count, why) in [
        (held.said, "was already said in the pull request"),
        (
            held.secrets,
            "is about a key or a password, which is never written there",
        ),
        (held.without_text, "got no text from the agent"),
    ] {
        if count > 0 {
            text.push_str(&format!(
                "\nLeft out: {count} finding(s), because it {why}."
            ));
        }
    }

    text
}

/// What GitHub receives. A comment about a line that the pull request does not show goes in
/// the text of the review, because GitHub refuses it in the line.
pub(super) fn body(
    texts: &Texts,
    drafts: &[&Draft],
    lines: &HashSet<(String, usize)>,
    head: &str,
) -> Value {
    let (inside, outside): (Vec<&Draft>, Vec<&Draft>) = drafts
        .iter()
        .partition(|draft| lines.contains(&(draft.file.clone(), draft.line)));
    let mut text = texts.opening.trim().to_string();

    for draft in outside {
        text.push_str(&format!(
            "\n\n`{}:{}`: {}",
            draft.file, draft.line, draft.text
        ));
    }

    let note = if texts.note.contains("athenna ai:review") {
        texts.note.trim()
    } else {
        "Written with the help of an AI, by `athenna ai:review`."
    };

    text.push_str(&format!("\n\n<sub>{note}</sub>"));

    let comments: Vec<Value> = inside
        .iter()
        .map(|draft| {
            json!({ "path": draft.file, "line": draft.line, "side": "RIGHT", "body": draft.text })
        })
        .collect();

    // `COMMENT` neither approves nor blocks. Without it, GitHub keeps a draft.
    json!({ "commit_id": head, "event": "COMMENT", "body": text, "comments": comments })
}

fn wrong(message: &str) -> Exception {
    Exception::new(message).code("E_SIMPLE_CLI")
}
