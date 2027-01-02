//! The helpers of the coding agent, in the format of each tool: `athenna-reader` finds and
//! reads code in a cheap model, and `athenna-reviewer` is one reviewer of a change.

use athenna_common::prelude::*;
use serde::Deserialize;
use serde_json::Value;

/// What `AGENTS.md` says about the reader, when the project has it.
pub(super) const RULE: &str = include_str!("../../helpers/reader_rule.md");

/// Claude Code decides by the description alone when to use a helper. A softer one was tried
/// in the reader, and it was never used.
const READER: Helper = Helper {
    name: "athenna-reader",
    description: "Finds and reads code, and answers a question about it with path:line. Use it proactively, before your first search, for every question about how something works, also when you think that it is in one file: it costs a fraction of reading the code yourself. It never changes a file.",
    instructions: include_str!("../../helpers/reader.md"),
};
const REVIEWER: Helper = Helper {
    name: "athenna-reviewer",
    description: "One reviewer of a change or of a route. Use it only when the skill athenna-review says so, with the file that `athenna ai:review --prepare` wrote for it. It never changes a file.",
    instructions: include_str!("../../helpers/reviewer.md"),
};

/// The folder of each tool, and the end of its files.
const TOOLS: [(&str, &str); 3] = [
    (".claude/agents/", ".md"),
    (".codex/agents/", ".toml"),
    (".opencode/agents/", ".md"),
];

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

struct Helper {
    name: &'static str,
    description: &'static str,
    instructions: &'static str,
}

impl Helper {
    fn claude(&self, model: &str) -> String {
        format!(
            "---\nname: {}\ndescription: \"{}\"\ntools: Read, Grep, Glob\nmodel: {model}\n---\n\n{}",
            self.name, self.description, self.instructions
        )
    }

    /// Codex has no read-only mode for one helper, so only the instructions say it.
    fn codex(&self, model: &str) -> String {
        format!(
            "name = \"{}\"\ndescription = \"{}\"\n{model}developer_instructions = '''\n{}'''\n",
            self.name, self.description, self.instructions
        )
    }

    /// Everything is denied first. The `.env` is denied again, because `read` would allow it.
    fn opencode(&self, model: &str) -> String {
        format!(
            "---\ndescription: \"{}\"\nmode: subagent\n{model}permission:\n  \"*\": deny\n  grep: allow\n  glob: allow\n  read:\n    \"*\": allow\n    \"*.env\": deny\n    \"*.env.*\": deny\n    \"*.env.example\": allow\n---\n\n{}",
            self.description, self.instructions
        )
    }
}

/// The path and the text of each file that the project wants. A reviewer uses the model of
/// the conversation, because a small one misses more.
pub(super) fn files(settings: &Settings) -> Vec<(String, String)> {
    let [claude, codex, opencode] =
        TOOLS.map(|(folder, end)| move |helper: &Helper| format!("{folder}{}{end}", helper.name));
    let mut files = vec![
        (claude(&REVIEWER), REVIEWER.claude("inherit")),
        (codex(&REVIEWER), REVIEWER.codex("")),
        (opencode(&REVIEWER), REVIEWER.opencode("")),
    ];

    if !settings.reader {
        return files;
    }

    files.push((claude(&READER), READER.claude("haiku")));
    files.push((
        codex(&READER),
        READER.codex("model = \"gpt-6-luna\"\nmodel_reasoning_effort = \"medium\"\n"),
    ));

    if let Some(model) = &settings.opencode_model {
        files.push((
            opencode(&READER),
            READER.opencode(&format!("model: {model}\n")),
        ));
    }

    files
}

/// Whether a file is of a helper, so an update may replace or delete it.
pub(super) fn is_helper(path: &str) -> bool {
    TOOLS.iter().any(|(folder, _)| {
        path.strip_prefix(folder)
            .is_some_and(|name| name.starts_with("athenna-") && !name.contains('/'))
    })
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
