//! `athenna ai:inspect`: reads one route as it is today, from the door to the answer.
//!
//! A first agent finds the route and its steps. Then the reviewers of `athenna ai:review` read
//! them, each one for its subject. Each step needs a line that exists, so a route that is not
//! there is an error, and never a route without problems.

#[cfg(test)]
mod tests;

use std::path::Path;

use athenna_artisan::CommandLogger;
use athenna_artisan::prelude::*;
use athenna_common::prelude::*;
use serde::{Deserialize, Serialize};

use super::change::Change;
use super::focus::{self, Context};
use super::report::Review;
use super::reviewer::Reviewer;
use super::{SUBJECTS, asks, finding, keep_only, prepare, route_asks, run, subjects};
use crate::lint::Project;

const METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];

/// Read one route from the door to the answer, with the coding agent of this computer.
///
/// It shows the steps of the route and what is wrong in them today. It changes nothing.
#[command("ai:inspect")]
pub struct InspectCommand {
    /// The route, as `GET /orders/:id`. The method may be left out when only one answers.
    #[argument]
    route: Vec<String>,

    /// Only these subjects, with commas: `security`, `data`, `performance` or `quality`.
    #[opt]
    only: Option<String>,

    /// The agent: `claude` or `codex`. Without it, the first one installed.
    #[opt]
    with: Option<String>,

    /// The model of the agent. Without it, the one that the agent uses.
    #[opt]
    model: Option<String>,

    /// Write the result as JSON.
    #[opt]
    json: bool,

    /// Write the texts of the reviewers in files, for the helpers of your agent. It calls no AI.
    #[opt]
    prepare: bool,
}

/// A route, and what runs for it.
#[derive(Debug, Serialize)]
pub(super) struct Route {
    pub(super) name: String,
    pub(super) steps: Vec<Step>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Step {
    pub(super) file: String,
    pub(super) line: usize,
    #[serde(skip_serializing)]
    code: String,
    pub(super) what: String,
}

#[derive(Deserialize)]
struct Found {
    found: bool,
    reason: String,
    steps: Vec<Step>,
}

impl Command for InspectCommand {
    async fn handle(&mut self) -> Result<()> {
        let name = name(&self.route)?;
        let groups = &SUBJECTS[..4];

        // A wrong name has to fail before an agent costs something.
        if let Some(only) = &self.only {
            subjects(only, groups)?;
        }

        let root = Project::find(&std::env::current_dir()?)?.root;

        if self.prepare {
            println!("{}", prepared(name, self.only.as_deref(), &root)?);

            return Ok(());
        }

        let reviewer = Reviewer::find(self.with.as_deref(), self.model.clone(), &root).await?;

        if !self.json {
            self.logger.info(format!(
                "{} is looking for {name}, and then the reviewers read it. It takes some minutes.",
                reviewer.agent.name()
            ));
        }

        let logger = (!self.json).then_some(&self.logger);
        let review = inspect(&reviewer, name, self.only.as_deref(), &root, logger).await?;

        review.show(self.json)
    }
}

/// The texts of the reviewers, before anybody knows the steps of the route.
fn prepared(name: String, only: Option<&str>, root: &Path) -> Result<String> {
    let change = Change::whole(root, std::iter::empty());
    let route = Route {
        name,
        steps: Vec::new(),
    };
    let context = Context {
        root,
        change: &change,
        pull: None,
        route: Some(&route),
    };
    let mut asks = route_asks(&context);

    if let Some(only) = only {
        keep_only(&mut asks, only, &SUBJECTS[..4])?;
    }

    prepare::route(&route.name, &asks, &context)
}

async fn inspect(
    reviewer: &Reviewer,
    name: String,
    only: Option<&str>,
    root: &Path,
    logger: Option<&CommandLogger>,
) -> Result<Review> {
    let answer = reviewer
        .ask(&focus::route_prompt(&name), &focus::route_schema())
        .await
        .map_err(|error| wrong(format!("The agent did not read {name}: {error}")))?;
    let found: Found = serde_json::from_value(answer.value)
        .map_err(|error| wrong(format!("The answer of the agent is not valid: {error}")))?;

    if !found.found {
        return Err(wrong(format!("{name} was not found. {}", found.reason)));
    }

    let total = found.steps.len();
    let steps: Vec<_> = found
        .steps
        .into_iter()
        .filter_map(|step| place(root, step))
        .collect();
    let lost = total - steps.len();

    if steps.is_empty() {
        let message = format!("The agent gave no step of {name} that exists in the code.");

        return Err(wrong(message));
    }

    let change = Change::whole(root, steps.iter().map(|step| step.file.as_str()));
    let route = Route { name, steps };
    let context = Context {
        root,
        change: &change,
        pull: None,
        route: Some(&route),
    };
    let mut asks = asks(&context, &[]);
    let mut review = Review::of_route(&change);

    review.dollars = answer.dollars;

    if lost > 0 {
        review.warnings.push(format!(
            "{lost} step(s) of the agent are not in the code, so they were left out"
        ));
    }

    if let Some(only) = only {
        keep_only(&mut asks, only, &SUBJECTS[..4])?;
        review
            .warnings
            .push(format!("Only this was reviewed: {only}"));
    }

    run(reviewer, asks, &context, &mut review, logger).await;
    review.add_secrets(&change);
    review.route = Some(route);
    Ok(review)
}

/// `GET /orders/:id`, from one text or two.
fn name(words: &[String]) -> Result<String> {
    let text = words.join(" ");
    let words: Vec<&str> = text.split_whitespace().collect();

    match words[..] {
        [path] if path.starts_with('/') => Ok(path.to_string()),
        [method, path]
            if path.starts_with('/') && METHODS.contains(&method.to_uppercase().as_str()) =>
        {
            Ok(format!("{} {path}", method.to_uppercase()))
        }
        _ => Err(wrong(
            "Say the route with its path, as `athenna ai:inspect GET /orders/:id`.".to_string(),
        )),
    }
}

fn place(root: &Path, mut step: Step) -> Option<Step> {
    (step.file, step.line) = finding::locate(root, &step.file, step.line, &step.code)?;
    Some(step)
}

fn wrong(message: String) -> Exception {
    Exception::new(message).code("E_SIMPLE_CLI")
}
