//! Check the files of `inventory/`, which list everything the Node.js version has.

use std::fs;
use std::path::Path;

use crate::Result;

const STAGES: [&str; 3] = ["not started", "in progress", "done"];
const STATUSES: [&str; 4] = ["pending", "ported", "replaced", "dropped"];

pub fn check(folder: &Path) -> Result<Vec<String>> {
    let mut problems = Vec::new();

    // The inventory stays on the machine of who ports a package, out of Git.
    if !folder.is_dir() {
        return Ok(problems);
    }

    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();

        if name != "README" {
            let found = check_package(&fs::read_to_string(&path)?);

            problems.extend(
                found
                    .into_iter()
                    .map(|problem| format!("{name}: {problem}")),
            );
        }
    }

    problems.sort();

    Ok(problems)
}

fn check_package(text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let stage = text
        .lines()
        .find_map(|line| line.strip_prefix("- Stage: "))
        .unwrap_or_default();

    if !STAGES.contains(&stage) {
        problems.push(format!(
            "stage `{stage}` must be one of: {}.",
            STAGES.join(", ")
        ));
    }

    for (status, item, notes) in text.lines().filter_map(parse_row) {
        if !STATUSES.contains(&status) {
            problems.push(format!("{item} has the unknown status `{status}`."));
        }

        if matches!(status, "replaced" | "dropped") && notes.is_empty() {
            problems.push(format!("{item} is {status}, but the notes do not say why."));
        }

        if status == "pending" && stage == "done" {
            problems.push(format!("{item} is pending, but the package is done."));
        }
    }

    problems
}

/// Get the status, the item and the notes of a table row.
fn parse_row(line: &str) -> Option<(&str, &str, &str)> {
    let mut cells = line
        .strip_prefix('|')?
        .strip_suffix('|')?
        .split('|')
        .map(str::trim);
    let status = cells.next()?;
    let item = cells.next().filter(|item| item.starts_with('`'))?;

    Some((status, item, cells.next_back()?))
}

#[cfg(test)]
mod tests {
    use super::check_package;

    fn package(stage: &str, row: &str) -> Vec<String> {
        check_package(&format!(
            "- Stage: {stage}\n\n| Status | Item | Notes |\n| --- | --- | --- |\n{row}"
        ))
    }

    #[test]
    fn accepts_pending_items_while_the_package_is_not_done() {
        assert!(package("in progress", "| pending | `Ioc.use` | method | 1 | 0 |  |").is_empty());
    }

    #[test]
    fn refuses_a_done_package_with_pending_items() {
        assert_eq!(
            package("done", "| pending | `Ioc.use` | method | 1 | 0 |  |"),
            ["`Ioc.use` is pending, but the package is done."]
        );
    }

    #[test]
    fn asks_why_something_was_dropped_or_replaced() {
        assert_eq!(
            package("done", "| dropped | `Ioc.fake` | method | 0 | 0 |  |").len(),
            1
        );
        assert_eq!(
            package("done", "| replaced | `Is.Null` | method | 9 | 0 |  |").len(),
            1
        );
        assert!(
            package(
                "done",
                "| dropped | `Ioc.fake` | method | 0 | 0 | Never used. |"
            )
            .is_empty()
        );
    }

    #[test]
    fn refuses_unknown_words() {
        assert_eq!(package("almost", "| maybe | `Ioc.use` |  |").len(), 2);
    }
}
