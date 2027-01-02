//! `athenna ai:review`: a review of the change, in the computer of who made it, with the agent
//! that the person already has.
//!
//! Each reviewer looks at one subject and only reads. Then another one tries to prove that
//! each finding is wrong, and only what is left is shown. When the branch has an open pull
//! request, one more checks the comments of the team and of the bots against the code.

mod change;
mod finding;
mod focus;
mod inspect;
mod post;
mod prepare;
mod pull;
mod report;
mod reviewer;
mod secret;
#[cfg(test)]
mod tests;

use std::path::Path;

use athenna_artisan::CommandLogger;
use athenna_artisan::prelude::*;
use athenna_common::prelude::*;
use serde_json::Value;
use tokio::task::JoinSet;

use crate::lint::Project;
use change::Change;
use finding::{Finding, Level};
use focus::{Context, Focus};
pub use inspect::InspectCommand;
use pull::{Comment, Pull};
use report::Review;
use reviewer::{Answer, Reviewer};

/// Review what changed, with the coding agent of this computer. It changes nothing.
///
/// It reads the open comments of the pull request of the branch too, and never answers them.
#[command("ai:review")]
pub struct ReviewCommand {
    /// Compare with this branch or commit, and not with the one that receives the change.
    #[opt]
    base: Option<String>,

    /// Read the comments of the pull request with this number.
    #[opt]
    pr: Option<u64>,

    /// Only these subjects, with commas: `security`, `data`, `performance`, `quality` or
    /// `comments`.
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

    /// Write the findings in the pull request, as comments. It shows them and asks first.
    #[opt]
    post: bool,
}

impl Command for ReviewCommand {
    async fn handle(&mut self) -> Result<()> {
        let root = Project::find(&std::env::current_dir()?)?.root;
        let pull = pull::read(&root, self.pr);

        if self.post {
            post::check(&root, &pull)?;
        }

        let change = self.change(&root, pull.as_ref().ok())?;
        let mut review = Review::new(&change, &pull);
        let has_comments = pull.as_ref().is_ok_and(|pull| !pull.comments.is_empty());

        if change.files.is_empty() && !has_comments {
            self.logger
                .success(format!("Nothing changed since {}.", change.base));

            return Ok(());
        }

        if let Ok(pull) = &pull
            && change::git(&root, &["rev-parse", "HEAD"])?.trim() != pull.head
        {
            review.warnings.push(
                "Your commits are not the ones of the pull request: push or pull them, or the \
                 comments may be about other code."
                    .to_string(),
            );
        }

        let context = Context {
            root: &root,
            change: &change,
            pull: pull.as_ref().ok(),
            route: None,
        };
        let all = pull.as_ref().map_or(0, |pull| pull.comments.len());

        review.skip_comments(all.saturating_sub(focus::COMMENTS_CHECKED));

        let mut asks = asks(&context, context.comments());

        if let Some(only) = &self.only {
            keep_only(&mut asks, only, &SUBJECTS)?;
            review
                .warnings
                .push(format!("Only this was reviewed: {only}"));
        }

        if self.prepare {
            review.add_secrets(&change);
            println!("{}", prepare::change(&asks, &context, &review)?);

            return Ok(());
        }

        let reviewer = Reviewer::find(self.with.as_deref(), self.model.clone(), &root).await?;

        if !self.json {
            self.logger.info(format!(
                "{}. {} reviewers of {} are reading, which takes some minutes.",
                review.about(),
                asks.len(),
                reviewer.agent.name()
            ));
        }

        let logger = (!self.json).then_some(&self.logger);

        run(&reviewer, asks, &context, &mut review, logger).await;
        review.add_secrets(&change);
        review.show(self.json)?;

        match &pull {
            Ok(pull) if self.post => {
                post::run(&self.prompt, &reviewer, &review, &context, pull).await
            }
            _ => Ok(()),
        }
    }
}

impl ReviewCommand {
    fn change(&self, root: &Path, pull: Option<&Pull>) -> Result<Change> {
        if let Some(base) = &self.base {
            return Change::read(root, Some(base));
        }

        // The branch of the pull request may be only in the server, or only here.
        for base in pull
            .iter()
            .flat_map(|pull| [format!("origin/{}", pull.base), pull.base.clone()])
        {
            if let Ok(change) = Change::read(root, Some(&base)) {
                return Ok(change);
            }
        }

        Change::read(root, None)
    }
}

/// One question for one reviewer.
struct Ask {
    name: &'static str,
    /// The name that `--only` takes.
    group: &'static str,
    prompt: String,
    schema: Value,
}

impl Ask {
    fn of(focus: Focus, context: &Context) -> Self {
        Self {
            name: focus.name(),
            group: focus.group(),
            prompt: focus.prompt(context),
            schema: focus::findings_schema(),
        }
    }
}

const PULL: &str = "comments";
/// What `--only` takes. The comments are the last one, because only a pull request has them.
const SUBJECTS: [&str; 5] = ["security", "data", "performance", "quality", PULL];

fn asks(context: &Context, comments: &[Comment]) -> Vec<Ask> {
    let mut asks = Vec::new();

    if !context.change.files.is_empty() {
        asks.extend(
            Focus::of(context.change)
                .into_iter()
                .map(|focus| Ask::of(focus, context)),
        );
    }

    if !comments.is_empty() {
        asks.push(Ask {
            name: PULL,
            group: PULL,
            prompt: focus::comments_prompt(comments, context),
            schema: focus::comments_schema(),
        });
    }

    asks
}

/// Every subject of a route, also while nobody knows its files.
fn route_asks(context: &Context) -> Vec<Ask> {
    Focus::ALL.map(|focus| Ask::of(focus, context)).into()
}

/// The names of `--only`, or an error when one is not in the list.
fn subjects<'a>(only: &'a str, list: &[&str]) -> Result<Vec<&'a str>> {
    let names: Vec<&str> = only.split(',').map(str::trim).collect();

    match names.iter().find(|name| !list.contains(name)) {
        Some(name) => {
            let message = format!("There is no subject `{name}`. Use {}.", list.join(", "));

            Err(Exception::new(message).code("E_SIMPLE_CLI"))
        }
        None => Ok(names),
    }
}

fn keep_only(asks: &mut Vec<Ask>, only: &str, list: &[&str]) -> Result<()> {
    let names = subjects(only, list)?;

    asks.retain(|ask| names.contains(&ask.group));

    if asks.is_empty() {
        let message = format!("This change has nothing to review about {only}.");

        return Err(Exception::new(message).code("E_SIMPLE_CLI"));
    }

    Ok(())
}

/// Run the reviewers at the same time, and then the one that checks what they found.
async fn run(
    reviewer: &Reviewer,
    asks: Vec<Ask>,
    context: &Context<'_>,
    review: &mut Review,
    logger: Option<&CommandLogger>,
) {
    let say = |text: String| {
        if let Some(logger) = logger {
            logger.info(text);
        }
    };
    let mut running = JoinSet::new();

    for ask in asks {
        let reviewer = reviewer.clone();

        running.spawn(async move {
            let answer = reviewer.ask(&ask.prompt, &ask.schema).await;

            (ask.name, ask.group, answer)
        });
    }

    while let Some(done) = running.join_next().await {
        match done {
            Ok((name, group, answer)) => {
                let before = review.findings.len();
                let did_answer = answer.is_ok();

                review.receive(name, group, answer, context.root, context.comments());

                if did_answer && name != PULL {
                    let count = review.findings.len() - before;

                    say(format!("{name}: read, with {count} finding(s) to check"));
                } else if did_answer {
                    say(format!("{name}: read"));
                }
            }
            Err(error) => review.failed.push(format!("a reviewer stopped: {error}")),
        }
    }

    if review.findings.is_empty() {
        return;
    }

    finding::sort(&mut review.findings);
    say(format!(
        "Trying to prove that each of the {} finding(s) is wrong",
        review.findings.len()
    ));

    let prompt = focus::verify_prompt(&review.findings, context);
    let answer = reviewer.ask(&prompt, &focus::verify_schema()).await;

    review.confirm(answer);
}

impl Review {
    /// Print it. A part that did not run is an error, and never a clean review.
    fn show(&self, json: bool) -> Result<()> {
        if json {
            println!("{}", serde_json::to_string_pretty(self)?);
        } else {
            println!("{}", self.text());
        }

        if self.failed.is_empty() {
            return Ok(());
        }

        let message = "The review is not complete: a part of it did not run.";

        Err(Exception::new(message).code("E_SIMPLE_CLI"))
    }

    fn receive(
        &mut self,
        name: &str,
        group: &str,
        answer: Result<Answer, String>,
        root: &Path,
        comments: &[Comment],
    ) {
        let result = answer.and_then(|answer| {
            self.dollars += answer.dollars;

            if name == PULL {
                let (replies, forgotten) = finding::replies(comments, &answer.value)?;

                self.replies = replies;
                self.skip_comments(forgotten.len());
            } else {
                let (found, lost) = finding::read(root, &answer.value)?;

                self.findings
                    .extend(found.into_iter().map(|finding| Finding {
                        subject: group.to_string(),
                        ..finding
                    }));
                self.without_line += lost;
            }

            Ok(())
        });

        if let Err(error) = result {
            self.failed.push(format!("{name}: {error}"));
        }
    }

    /// A key in the code needs no opinion, so it does not go to the last reviewer.
    fn add_secrets(&mut self, change: &Change) {
        for (file, line) in &change.secrets {
            self.findings.push(Finding {
                file: file.clone(),
                line: *line,
                code: String::new(),
                level: Level::Important,
                subject: "security".to_string(),
                problem: "This looks like a real key or password in the code.".to_string(),
                effect: "Whoever reads the repository, now or later, can use it. Git keeps it \
                         even after the line is deleted."
                    .to_string(),
                fix: "Create a new one in the service and turn this one off. Read it from the \
                      environment, in `src/config`."
                    .to_string(),
            });
        }

        finding::sort(&mut self.findings);
    }

    fn confirm(&mut self, answer: Result<Answer, String>) {
        let confirmed = answer.and_then(|answer| {
            self.dollars += answer.dollars;

            finding::confirm(self.findings.clone(), &answer.value)
        });

        match confirmed {
            Ok((findings, left_out)) => {
                self.findings = findings;
                self.left_out = left_out;
            }
            Err(error) => self.failed.push(format!(
                "the check of the findings, so some may be wrong: {error}"
            )),
        }
    }
}
