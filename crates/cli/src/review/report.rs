//! What the person, or the agent that asked, reads at the end.

use serde::Serialize;

use super::change::Change;
use super::finding::{Finding, LeftOut, Level, Reply, Verdict};
use super::inspect::Route;
use super::pull::Pull;

#[derive(Debug, Default, Serialize)]
pub(super) struct Review {
    /// The route that was read, when it was not a change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) route: Option<Route>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(super) base: String,
    pub(super) files: usize,
    pub(super) lines: usize,
    pub(super) pull_request: Option<String>,
    pub(super) warnings: Vec<String>,
    pub(super) findings: Vec<Finding>,
    pub(super) replies: Vec<Reply>,
    /// Comments that nobody checked.
    pub(super) skipped_comments: usize,
    /// Findings that the last reviewer proved wrong, or that were repeated.
    pub(super) left_out: Vec<LeftOut>,
    /// Findings about a line that does not exist.
    pub(super) without_line: usize,
    /// The parts that did not run, which is not the same as finding nothing.
    pub(super) failed: Vec<String>,
    pub(super) dollars: f64,
}

impl Review {
    pub(super) fn new(change: &Change, pull: &Result<Pull, String>) -> Self {
        let mut warnings = change.notes.clone();

        if change.is_large() {
            warnings.push(format!(
                "{} lines is a lot for one review: a smaller change gets a better one",
                change.lines
            ));
        }

        if let Err(reason) = pull {
            warnings.push(format!("No comments of a pull request were read: {reason}"));
        }

        Self {
            base: change.base.clone(),
            files: change.files.len(),
            lines: change.lines,
            pull_request: pull.as_ref().ok().map(|pull| pull.url.clone()),
            warnings,
            ..Self::default()
        }
    }

    pub(super) fn of_route(change: &Change) -> Self {
        Self {
            files: change.files.len(),
            lines: change.lines,
            ..Self::default()
        }
    }

    pub(super) fn skip_comments(&mut self, count: usize) {
        self.skipped_comments += count;
    }

    pub(super) fn about(&self) -> String {
        let change = format!(
            "{} file(s) and {} line(s) since {}",
            self.files, self.lines, self.base
        );

        match &self.pull_request {
            Some(url) => format!("{change}, in {url}"),
            None => change,
        }
    }

    pub(super) fn text(&self) -> String {
        let mut text = String::new();

        if let Some(route) = &self.route {
            text.push_str(&format!("\n{}\n", route.name));

            for (index, step) in route.steps.iter().enumerate() {
                text.push_str(&format!(
                    "  {}. {}:{}  {}\n",
                    index + 1,
                    step.file,
                    step.line,
                    step.what
                ));
            }
        }

        text.push_str(&self.found());

        if self.findings.is_empty() && self.files > 0 && self.failed.is_empty() {
            text.push_str("\nThe reviewers found nothing to fix.\n");
        }

        for (verdict, title) in [
            (Verdict::Fix, "COMMENTS TO FIX"),
            (Verdict::Ask, "COMMENTS FOR A PERSON TO DECIDE"),
            (Verdict::Disagree, "COMMENTS THAT DO NOT HOLD"),
            (Verdict::Done, "COMMENTS ALREADY SOLVED"),
        ] {
            text.push_str(&self.replies_of(verdict, title));
        }

        text.push_str(&self.end());
        text
    }

    /// What is known before the reviewers read: the keys in the code, and the warnings.
    pub(super) fn look(&self) -> String {
        format!("{}{}\n", self.found(), self.end())
    }

    fn found(&self) -> String {
        let mut text = String::new();

        for (level, title) in [(Level::Important, "IMPORTANT"), (Level::Small, "SMALL")] {
            for finding in self
                .findings
                .iter()
                .filter(|finding| finding.level == level)
            {
                text.push_str(&format!(
                    "\n{title}  {}:{}\n  {}\n  Effect: {}\n  Fix: {}\n",
                    finding.file, finding.line, finding.problem, finding.effect, finding.fix
                ));
            }
        }

        text
    }

    fn replies_of(&self, verdict: Verdict, title: &str) -> String {
        let mut replies = self
            .replies
            .iter()
            .filter(|reply| reply.verdict == verdict)
            .peekable();

        if replies.peek().is_none() {
            return String::new();
        }

        let mut text = format!("\n{title}\n");

        for reply in replies {
            let place = match reply.file.as_str() {
                "" => String::new(),
                file => format!("{file}:{}  ", reply.line),
            };

            text.push_str(&format!("  {place}{}\n    {}\n", reply.author, reply.why));

            if !reply.todo.is_empty() {
                text.push_str(&format!("    To do: {}\n", reply.todo));
            }

            text.push_str(&format!("    {}\n", reply.url));
        }

        text
    }

    fn end(&self) -> String {
        let mut lines = Vec::new();

        lines.extend(
            self.failed
                .iter()
                .map(|part| format!("DID NOT RUN  {part}")),
        );
        lines.extend(
            self.warnings
                .iter()
                .map(|warning| format!("LOOK  {warning}")),
        );

        if self.skipped_comments > 0 {
            lines.push(format!(
                "LOOK  {} comment(s) were not checked: read them in the pull request",
                self.skipped_comments
            ));
        }

        let nothing = self
            .replies
            .iter()
            .filter(|reply| reply.verdict == Verdict::Nothing);

        lines.extend(nothing.map(|reply| {
            format!(
                "Asks for nothing in the code: {}, {}",
                reply.author, reply.url
            )
        }));

        let wrong = self.left_out.len() + self.without_line;

        if wrong > 0 {
            lines.push(format!(
                "{wrong} finding(s) were left out: repeated, or proved wrong. `--json` has them in `left_out`, with the reason."
            ));
        }

        if self.dollars > 0.0 {
            lines.push(format!("Cost: about $ {:.2} of your agent.", self.dollars));
        }

        format!("\n{}", lines.join("\n"))
    }
}
