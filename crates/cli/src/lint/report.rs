//! The text of the findings: the rule once, its places under it, and what to do.

use std::fmt::Write;

use super::finding::Finding;

/// How many places of each rule are shown, so the answer fits in the context of an agent.
const PLACES: usize = 10;

pub(super) fn text(findings: &[Finding], all: bool) -> String {
    let mut text = String::new();

    for group in findings.chunk_by(|a, b| a.rule == b.rule) {
        let rule = group[0].rule;
        let shown = if all {
            group.len()
        } else {
            group.len().min(PLACES)
        };

        let _ = writeln!(text, "{} ({})\n  {}", rule.name(), group.len(), rule.help());

        for finding in &group[..shown] {
            let _ = writeln!(
                text,
                "  {}:{} {}",
                finding.file, finding.line, finding.message
            );
        }

        if shown < group.len() {
            let _ = writeln!(text, "  and {} more: run with `--all`", group.len() - shown);
        }

        text.push('\n');
    }

    text
}
