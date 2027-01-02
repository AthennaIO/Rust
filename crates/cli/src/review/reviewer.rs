//! Runs the agent that the person already has, only to read, and gets its answer as JSON.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use athenna_common::prelude::*;
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// The most time of one reviewer.
const LIMIT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Agent {
    Claude,
    Codex,
}

#[derive(Debug, Clone)]
pub(super) struct Reviewer {
    pub(super) agent: Agent,
    pub(super) program: PathBuf,
    pub(super) model: Option<String>,
    pub(super) root: PathBuf,
}

/// What a reviewer said, and what it cost when the agent tells it.
#[derive(Debug)]
pub(super) struct Answer {
    pub(super) value: Value,
    pub(super) dollars: f64,
}

impl Agent {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }
}

impl Reviewer {
    /// The agent with the name, or the first one installed.
    pub(super) async fn find(
        name: Option<&str>,
        model: Option<String>,
        root: &Path,
    ) -> Result<Self> {
        for agent in [Agent::Claude, Agent::Codex] {
            if name.is_some_and(|name| name != agent.name()) {
                continue;
            }

            let version = Command::new(agent.name()).arg("--version").output().await;

            if version.is_ok_and(|output| output.status.success()) {
                return Ok(Self {
                    agent,
                    program: agent.name().into(),
                    model,
                    root: root.to_path_buf(),
                });
            }
        }

        let message = match name {
            Some("claude" | "codex") => "The agent of `--with` is not installed.",
            Some(_) => {
                "`--with` takes `claude` or `codex`. In another agent, ask for a review: it uses `--prepare`."
            }
            None => {
                "The review needs Claude Code or Codex. In another agent, ask for a review: it uses `athenna ai:review --prepare`."
            }
        };

        Err(Exception::new(message).code("E_SIMPLE_CLI"))
    }

    /// Ask one thing, and wait for the JSON of the schema. The error is a text to show.
    pub(super) async fn ask(&self, prompt: &str, schema: &Value) -> Result<Answer, String> {
        let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut command = self.command(schema, folder.path())?;
        let mut child = command
            .current_dir(&self.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| error.to_string())?;
        let input = child.stdin.take();
        let work = async {
            if let Some(mut input) = input {
                // An agent that closes early says why in its own error.
                let _ = input.write_all(prompt.as_bytes()).await;
            }

            child.wait_with_output().await
        };
        let output = tokio::time::timeout(LIMIT, work)
            .await
            .map_err(|_| format!("it took more than {} minutes", LIMIT.as_secs() / 60))?
            .map_err(|error| error.to_string())?;
        let shown = String::from_utf8_lossy(&output.stdout);

        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            let last = error
                .lines()
                .chain(shown.lines())
                .rfind(|line| !line.is_empty());

            return Err(last
                .unwrap_or("it failed without a reason")
                .chars()
                .take(300)
                .collect());
        }

        match self.agent {
            Agent::Claude => read_claude(&shown),
            Agent::Codex => read_codex(folder.path()),
        }
    }

    /// Each agent may only read the project, and gets no server, plugin or hook of the person.
    fn command(&self, schema: &Value, folder: &Path) -> Result<Command, String> {
        let mut command = Command::new(&self.program);

        match self.agent {
            Agent::Claude => {
                command
                    .args(["-p", "--tools", "Read,Grep,Glob", "--strict-mcp-config"])
                    .args(["--setting-sources", "", "--no-session-persistence"])
                    .args(["--output-format", "json", "--json-schema"])
                    .arg(schema.to_string());
            }
            Agent::Codex => {
                let path = folder.join("schema.json");

                std::fs::write(&path, schema.to_string()).map_err(|error| error.to_string())?;
                command
                    .args(["exec", "--sandbox", "read-only", "--ephemeral"])
                    .args([
                        "--ignore-user-config",
                        "--color",
                        "never",
                        "--output-schema",
                    ])
                    .arg(path)
                    .arg("--output-last-message")
                    .arg(folder.join("answer.json"));
            }
        }

        if let Some(model) = &self.model {
            command.args(["--model", model]);
        }

        if self.agent == Agent::Codex {
            command.arg("-");
        }

        Ok(command)
    }
}

fn read_claude(text: &str) -> Result<Answer, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    // Some versions give all the messages, and the result is the last one.
    let result = match &value {
        Value::Array(messages) => messages.last().unwrap_or(&Value::Null),
        other => other,
    };

    if result["is_error"] == true || !result["structured_output"].is_object() {
        let reason = result["result"].as_str().unwrap_or("it gave no answer");

        return Err(reason.chars().take(300).collect());
    }

    Ok(Answer {
        value: result["structured_output"].clone(),
        dollars: result["total_cost_usd"].as_f64().unwrap_or_default(),
    })
}

fn read_codex(folder: &Path) -> Result<Answer, String> {
    let text = std::fs::read_to_string(folder.join("answer.json"))
        .map_err(|_| "it gave no answer".to_string())?;

    Ok(Answer {
        value: serde_json::from_str(&text).map_err(|error| error.to_string())?,
        dollars: 0.0,
    })
}
