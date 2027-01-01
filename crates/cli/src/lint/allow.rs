//! `// athenna-allow rule_name: the reason`, which turns a rule off in one place.

use std::ops::RangeInclusive;

use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use super::finding::{Finding, Rule};
use super::{Findings, Source};

/// Read the rule and the reason of a line of comment.
fn read(line: &str) -> Option<(&str, &str)> {
    let text = line.strip_prefix("athenna-allow")?;
    let (rule, reason) = text.split_once(':').unwrap_or((text, ""));

    Some((rule.trim(), reason.trim()))
}

pub(super) fn check(source: &Source, findings: &mut Findings) {
    for comment in &source.comments {
        for (rule, reason) in comment.lines.iter().filter_map(|line| read(line)) {
            if Rule::from_name(rule).is_none() {
                let message = format!("the lint has no rule `{rule}`");

                findings.add(Rule::AllowWithoutReason, comment.line, message);
            } else if reason.is_empty() {
                let message = format!("this turns `{rule}` off");

                findings.add(Rule::AllowWithoutReason, comment.line, message);
            }
        }
    }
}

/// The places of a file where a rule is off.
pub(super) struct Allowed(Vec<(Rule, RangeInclusive<usize>)>);

impl Allowed {
    pub(super) fn of(source: &Source) -> Self {
        let mut allowed = Vec::new();

        for comment in &source.comments {
            for (rule, reason) in comment.lines.iter().filter_map(|line| read(line)) {
                if let Some(rule) = Rule::from_name(rule).filter(|_| !reason.is_empty()) {
                    allowed.push((rule, comment.line..=end_of_item(source, comment.end + 1)));
                }
            }
        }

        Self(allowed)
    }

    /// A rule about the file is off with an allow anywhere in it.
    pub(super) fn has(&self, finding: &Finding) -> bool {
        self.0.iter().any(|(rule, lines)| {
            *rule == finding.rule && (rule.is_of_file() || lines.contains(&finding.line))
        })
    }
}

/// The last line of the item or statement that starts in this line.
fn end_of_item(source: &Source, line: usize) -> usize {
    let line = source.first_code(line);
    let mut item = Item {
        source,
        line,
        end: line,
    };

    item.visit_file(&source.syntax);

    item.end
}

struct Item<'a> {
    source: &'a Source,
    line: usize,
    end: usize,
}

impl Item<'_> {
    fn see(&mut self, item: &impl Spanned) {
        let span = item.span();

        // The allow may be between the description of the item and its code.
        if self.source.first_code(span.start().line) == self.line {
            self.end = self.end.max(span.end().line);
        }
    }
}

impl<'a> Visit<'a> for Item<'_> {
    fn visit_item(&mut self, item: &'a syn::Item) {
        self.see(item);
        visit::visit_item(self, item);
    }

    fn visit_impl_item(&mut self, item: &'a syn::ImplItem) {
        self.see(item);
        visit::visit_impl_item(self, item);
    }

    fn visit_trait_item(&mut self, item: &'a syn::TraitItem) {
        self.see(item);
        visit::visit_trait_item(self, item);
    }

    fn visit_stmt(&mut self, statement: &'a syn::Stmt) {
        self.see(statement);
        visit::visit_stmt(self, statement);
    }
}
