//! `athenna-reader`: a helper of the coding agent, in a cheaper model, that finds and reads
//! code. Each tool has its own format, and the instructions are the same.

use athenna_common::prelude::*;
use serde::Deserialize;
use serde_json::Value;

/// What `AGENTS.md` says about the reader, when the project has it.
pub(super) const RULE: &str = include_str!("../../reader/rule.md");
const INSTRUCTIONS: &str = include_str!("../../reader/instructions.md");
/// Claude Code decides by this text alone when to use the reader. A softer one was tried, and
/// it was never used.
const DESCRIPTION: &str = "Finds and reads code, and answers a question about it with path:line. Use it proactively, before your first search, for every question about how something works, also when you think that it is in one file: it costs a fraction of reading the code yourself. It never changes a file.";

const CLAUDE: &str = ".claude/agents/athenna-reader.md";
const CODEX: &str = ".codex/agents/athenna-reader.toml";
const OPENCODE: &str = ".opencode/agents/athenna-reader.md";

/// The files of the reader, which an update may replace or delete.
pub(super) const PATHS: [&str; 3] = [CLAUDE, CODEX, OPENCODE];

/// `[package.metadata.athenna.agents]`, or `[workspace.metadata.athenna.agents]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    /// Whether the project has the reader.
    pub(crate) reader: bool,
    /// The cheap model of OpenCode, as `provider/model`. Each person has other providers, so
    /// without it OpenCode has no reader.
    pub(crate) opencode_model: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            reader: true,
            opencode_model: None,
        }
    }
}

impl Settings {
    pub(crate) fn read(value: Value) -> Result<Self> {
        let settings: Self = serde_json::from_value(value).map_err(|error| {
            wrong(&format!(
                "the settings of the agents in `Cargo.toml` are wrong: {error}"
            ))
        })?;

        match &settings.opencode_model {
            Some(model) if !is_model(model) => Err(wrong(&format!(
                "`opencode_model` is `{model}`, and it has to be as `provider/model`: `opencode models` lists them"
            ))),
            _ => Ok(settings),
        }
    }
}

/// The path and the text of each file that the project wants.
pub(super) fn files(settings: &Settings) -> Vec<(&'static str, String)> {
    if !settings.reader {
        return Vec::new();
    }

    let mut files = vec![(CLAUDE, claude()), (CODEX, codex())];

    if let Some(model) = &settings.opencode_model {
        files.push((OPENCODE, opencode(model)));
    }

    files
}

fn claude() -> String {
    format!(
        "---\nname: athenna-reader\ndescription: \"{DESCRIPTION}\"\ntools: Read, Grep, Glob\nmodel: haiku\n---\n\n{INSTRUCTIONS}"
    )
}

/// Codex has no read-only mode for one helper, so only the instructions say it.
fn codex() -> String {
    format!(
        "name = \"athenna-reader\"\ndescription = \"{DESCRIPTION}\"\nmodel = \"gpt-6-luna\"\nmodel_reasoning_effort = \"medium\"\ndeveloper_instructions = '''\n{INSTRUCTIONS}'''\n"
    )
}

/// Everything is denied first. The `.env` is denied again, because `read` would allow it.
fn opencode(model: &str) -> String {
    format!(
        "---\ndescription: \"{DESCRIPTION}\"\nmode: subagent\nmodel: {model}\npermission:\n  \"*\": deny\n  grep: allow\n  glob: allow\n  read:\n    \"*\": allow\n    \"*.env\": deny\n    \"*.env.*\": deny\n    \"*.env.example\": allow\n---\n\n{INSTRUCTIONS}"
    )
}

/// It goes in the header of a file, so nothing else may come with it.
fn is_model(text: &str) -> bool {
    let is_known = |char: char| char.is_ascii_alphanumeric() || "-_.:/@".contains(char);

    text.split_once('/')
        .is_some_and(|(provider, model)| !provider.is_empty() && !model.is_empty())
        && text.chars().all(is_known)
}

fn wrong(message: &str) -> Exception {
    Exception::new(message).code("E_SIMPLE_CLI")
}
