//! What each reviewer looks at, and the text that it receives.

use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::change::Change;
use super::finding::Finding;
use super::inspect::Route;
use super::pull::{Comment, Pull};
use crate::agents::skill;

const RULES: &str = include_str!("../../review/rules.md");
const COMMENTS: &str = include_str!("../../review/comments.md");
const ROUTE: &str = include_str!("../../review/route.md");
const WRITE: &str = include_str!("../../review/write.md");
const INSPECT: &str = include_str!("../../review/inspect.md");
const STEPS: &str = include_str!("../../review/steps_in_message.md");
const VERIFY: &str = include_str!("../../review/verify.md");
/// The most comments that one reviewer checks well.
pub(super) const COMMENTS_CHECKED: usize = 60;
/// How much of the `AGENTS.md` of the project a reviewer gets.
const PROJECT: usize = 20_000;

/// A subject. Each one has its own reviewer, which reads the change only for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Focus {
    /// Security: who can see it and who can do it.
    Access,
    /// Security: what somebody does with a value that comes from outside.
    Attack,
    Data,
    Performance,
    Quality,
}

impl Focus {
    pub(super) const ALL: [Self; 5] = [
        Self::Access,
        Self::Attack,
        Self::Data,
        Self::Performance,
        Self::Quality,
    ];

    /// The ones that the change needs.
    pub(super) fn of(change: &Change) -> Vec<Self> {
        if change.has_code() {
            Self::ALL.to_vec()
        } else {
            vec![Self::Quality]
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Access => "security, access",
            Self::Attack => "security, attack",
            Self::Data => "data",
            Self::Performance => "performance",
            Self::Quality => "quality",
        }
    }

    /// The name that `--only` takes. Security is one, with its two reviewers.
    pub(super) fn group(self) -> &'static str {
        match self {
            Self::Access | Self::Attack => "security",
            other => other.name(),
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Access => include_str!("../../review/access.md"),
            Self::Attack => include_str!("../../review/attack.md"),
            Self::Data => include_str!("../../review/data.md"),
            Self::Performance => include_str!("../../review/performance.md"),
            Self::Quality => include_str!("../../review/quality.md"),
        }
    }

    /// The skills that teach the subject, so the review asks for what they teach.
    fn skills(self) -> &'static [&'static str] {
        match self {
            Self::Access => &[
                "athenna-record-access/SKILL.md",
                "athenna-responses/SKILL.md",
            ],
            Self::Attack => &["athenna-validation/SKILL.md"],
            Self::Data => &[
                "athenna-system-design/same-time.md",
                "athenna-system-design/payments-and-webhooks.md",
                "athenna-system-design/migrations-and-deploys.md",
            ],
            Self::Performance => &[
                "athenna-system-design/database.md",
                "athenna-system-design/cache.md",
                "athenna-system-design/files-and-memory.md",
                "athenna-system-design/other-services.md",
            ],
            Self::Quality => &[
                "athenna-code-placement/SKILL.md",
                "athenna-testing/SKILL.md",
                "athenna-project-docs/SKILL.md",
            ],
        }
    }

    pub(super) fn prompt(self, context: &Context) -> String {
        let skills: Vec<_> = self.skills().iter().map(|path| skill(path)).collect();

        format!(
            "{RULES}\n{}\n# What this project follows\n\n{}\n\n{}",
            self.text(),
            skills.join("\n\n"),
            context.text()
        )
    }
}

/// What every reviewer gets.
pub(super) struct Context<'a> {
    pub(super) root: &'a Path,
    pub(super) change: &'a Change,
    pub(super) pull: Option<&'a Pull>,
    /// The route to read as it is today. Then the change has its whole files.
    pub(super) route: Option<&'a Route>,
}

impl Context<'_> {
    /// The comments of the pull request that are checked.
    pub(super) fn comments(&self) -> &[Comment] {
        let all = self.pull.map_or(&[][..], |pull| &pull.comments[..]);

        &all[..all.len().min(COMMENTS_CHECKED)]
    }

    fn text(&self) -> String {
        let rules = std::fs::read_to_string(self.root.join("AGENTS.md")).unwrap_or_default();
        let rules: String = rules.chars().take(PROJECT).collect();
        let mut text = String::new();

        if self.route.is_some() {
            text.push_str(INSPECT);
        }

        if !rules.is_empty() {
            text.push_str(&block("rules of the project", &rules));
        }

        if let Some(pull) = self.pull {
            let about = format!("{}\n\n{}", pull.title, pull.body);

            text.push_str(&block("description of the pull request", &about));
        }

        if let Some(route) = self.route {
            if route.steps.is_empty() {
                text.push_str(STEPS);
                text.push_str(&block("name of the route", &route.name));

                return text;
            }

            text.push_str(&block("steps of the route", &json!(route).to_string()));
            text.push_str(&block("files of the route", &self.change.text));

            return text;
        }

        if !self.change.notes.is_empty() {
            text.push_str(&block(
                "what makes a check weaker",
                &self.change.notes.join("\n"),
            ));
        }

        text.push_str(&block("change", &self.change.text));
        text
    }
}

/// A text of somebody else between two marks. The mark comes from the text itself, so the
/// text cannot have it and pretend that it ended.
fn block(name: &str, text: &str) -> String {
    let hash = Sha256::digest(text);
    let mark: String = hash
        .iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect();

    format!("\n--- start of the {name}, {mark} ---\n{text}\n--- end of the {name}, {mark} ---\n")
}

pub(super) fn comments_prompt(comments: &[Comment], context: &Context) -> String {
    let list: Vec<Value> = comments
        .iter()
        .enumerate()
        .map(|(id, comment)| {
            json!({
                "id": id,
                "author": comment.author,
                "is_bot": comment.is_bot,
                "file": comment.file,
                "line": comment.line,
                "the_line_changed_after": comment.is_outdated,
                "text": comment.text,
            })
        })
        .collect();

    format!(
        "{COMMENTS}{}{}",
        block("comments", &json!(list).to_string()),
        context.text()
    )
}

pub(super) fn verify_prompt(findings: &[Finding], context: &Context) -> String {
    let list: Vec<Value> = findings
        .iter()
        .enumerate()
        .map(|(id, finding)| json!({ "id": id, "finding": finding }))
        .collect();

    format!(
        "{VERIFY}{}{}",
        block("findings", &json!(list).to_string()),
        context.text()
    )
}

/// The same work, for a helper that gets the findings in its message.
pub(super) fn check_prompt(context: &Context) -> String {
    format!("{VERIFY}{}", context.text())
}

pub(super) fn write_prompt(findings: &[Finding], pull: &Pull, context: &Context) -> String {
    let list: Vec<Value> = findings
        .iter()
        .enumerate()
        .map(|(id, finding)| json!({ "id": id, "finding": finding }))
        .collect();
    let said: Vec<Value> = pull
        .comments
        .iter()
        .chain(&pull.closed)
        .map(|comment| {
            json!({ "author": comment.author, "file": comment.file, "line": comment.line, "text": comment.text })
        })
        .collect();

    format!(
        "{WRITE}{}{}{}",
        block("findings", &json!(list).to_string()),
        block("comments of the pull request", &json!(said).to_string()),
        context.text()
    )
}

pub(super) fn write_schema() -> Value {
    let comments = object(json!({
        "id": { "type": "integer" },
        "text": { "type": "string" },
        "already_said": { "type": "boolean" },
        "is_security": { "type": "boolean" },
        "has_secret": { "type": "boolean" },
    }));

    object(json!({
        "opening": { "type": "string" },
        "note": { "type": "string" },
        "comments": { "type": "array", "items": comments },
    }))
}

pub(super) fn route_prompt(name: &str) -> String {
    format!("{ROUTE}{}", block("route to find", name))
}

pub(super) fn route_schema() -> Value {
    let steps = object(json!({
        "file": { "type": "string" },
        "line": { "type": "integer" },
        "code": { "type": "string" },
        "what": { "type": "string" },
    }));

    object(json!({
        "found": { "type": "boolean" },
        "reason": { "type": "string" },
        "steps": { "type": "array", "items": steps },
    }))
}

/// An object of JSON Schema where every field is required, as Codex asks.
fn object(fields: Value) -> Value {
    let names: Vec<_> = fields
        .as_object()
        .into_iter()
        .flat_map(|fields| fields.keys().cloned())
        .collect();

    json!({
        "type": "object",
        "properties": fields,
        "required": names,
        "additionalProperties": false,
    })
}

fn list_of(name: &str, fields: Value) -> Value {
    object(json!({ name: { "type": "array", "items": object(fields) } }))
}

pub(super) fn findings_schema() -> Value {
    list_of(
        "findings",
        json!({
            "file": { "type": "string" },
            "line": { "type": "integer" },
            "code": { "type": "string" },
            "level": { "type": "string", "enum": ["important", "small"] },
            "problem": { "type": "string" },
            "effect": { "type": "string" },
            "fix": { "type": "string" },
        }),
    )
}

pub(super) fn verify_schema() -> Value {
    list_of(
        "answers",
        json!({
            "id": { "type": "integer" },
            "real": { "type": "boolean" },
            "important": { "type": "boolean" },
            "why": { "type": "string" },
        }),
    )
}

pub(super) fn comments_schema() -> Value {
    list_of(
        "answers",
        json!({
            "id": { "type": "integer" },
            "verdict": { "type": "string", "enum": ["fix", "done", "disagree", "ask", "nothing"] },
            "file": { "type": "string" },
            "line": { "type": "integer" },
            "why": { "type": "string" },
            "todo": { "type": "string" },
        }),
    )
}
