//! The Markdown of the guide, as an agent reads it: without the lines that only the tests of
//! the examples need, and with links that work out of the repository.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

use crate::guide::{Heading, REPOSITORY, SITE};

/// One line of a page, and the language of the code block that it is in.
struct Line<'a> {
    text: &'a str,
    code: Option<&'a str>,
    fence: bool,
}

/// Each line, with the code block that it belongs to.
fn lines(source: &str) -> impl Iterator<Item = Line<'_>> {
    let mut open: Option<&str> = None;

    source.lines().map(move |text| {
        let Some(info) = text.trim_start().strip_prefix("```") else {
            return Line {
                text,
                code: open,
                fence: false,
            };
        };

        let language = info.split([',', ' ']).next().unwrap_or_default();

        open = match open {
            Some(_) => None,
            None => Some(language),
        };

        Line {
            text,
            code: open,
            fence: true,
        }
    })
}

/// The page without its table of contents and the hidden lines of the examples, and with
/// each link to a file of the repository as an address.
pub(crate) fn publish(source: &str, file: &Path, slugs: &HashMap<PathBuf, String>) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_contents = true;

    for line in lines(source) {
        if line.fence {
            let indent = &line.text[..line.text.len() - line.text.trim_start().len()];

            // The blank lines around the hidden ones go too.
            if line.code.is_none() {
                while out.last().is_some_and(|last| last.trim().is_empty()) {
                    out.pop();
                }
            }

            out.push(format!("{indent}```{}", line.code.unwrap_or_default()));
            continue;
        }

        if let Some(language) = line.code {
            let starts = out
                .last()
                .is_some_and(|last| last.trim_start().starts_with("```"));

            if language == "rust" && is_hidden(line.text) || starts && line.text.trim().is_empty() {
                continue;
            }

            out.push(if language == "rust" {
                show_hash(line.text)
            } else {
                line.text.to_string()
            });
            continue;
        }

        if in_contents {
            let text = line.text.trim_start();

            if text.starts_with("- [") && text.contains("](#") {
                continue;
            }

            in_contents = !line.text.starts_with("## ");
        }

        out.push(links(line.text, file, slugs));
    }

    let mut text = out.join("\n");

    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }

    format!("{}\n", text.trim())
}

/// The page with a command after its title.
pub(crate) fn with_command(markdown: &str, command: &str) -> String {
    match markdown.split_once("\n\n") {
        Some((title, rest)) => format!("{title}\n\n```shell\n{command}\n```\n\n{rest}"),
        None => markdown.to_string(),
    }
}

/// A line that rustdoc hides: `# use athenna::prelude::*;`.
fn is_hidden(line: &str) -> bool {
    let line = line.trim();

    line == "#" || line.starts_with("# ")
}

/// `##` is how rustdoc writes a line that starts with `#`.
fn show_hash(line: &str) -> String {
    let text = line.trim_start();

    match text.strip_prefix("##") {
        Some(rest) => format!("{}#{rest}", &line[..line.len() - text.len()]),
        None => line.to_string(),
    }
}

/// Change the target of each link of a line.
fn links(line: &str, file: &Path, slugs: &HashMap<PathBuf, String>) -> String {
    let mut out = String::new();
    let mut rest = line;

    while let Some(start) = rest.find("](") {
        let (before, after) = rest.split_at(start + 2);
        let Some(end) = after.find(')') else { break };

        out.push_str(before);
        out.push_str(&address(&after[..end], file, slugs));
        rest = &after[end..];
    }

    out + rest
}

fn address(target: &str, file: &Path, slugs: &HashMap<PathBuf, String>) -> String {
    if target.contains("://") || target.starts_with(['#', '/']) || target.starts_with("mailto:") {
        return target.to_string();
    }

    let (path, anchor) = match target.split_once('#') {
        Some((path, anchor)) => (path, format!("#{anchor}")),
        None => (target, String::new()),
    };
    let path = normalize(&file.parent().unwrap_or(file).join(path));

    match slugs.get(&path) {
        Some(slug) => format!("{SITE}/docs/{slug}.md{anchor}"),
        None => format!("{REPOSITORY}/{}{anchor}", path.display()),
    }
}

/// The path without `..`, so two ways to write it are the same.
pub(crate) fn normalize(path: &Path) -> PathBuf {
    let mut parts = PathBuf::new();

    for component in path.components() {
        match component {
            Component::ParentDir => {
                parts.pop();
            }
            Component::CurDir => {}
            other => parts.push(other),
        }
    }

    parts
}

/// The headings of a page, with the text under each one, which the search reads.
pub(crate) fn headings(markdown: &str) -> Vec<Heading> {
    let mut found: Vec<Heading> = Vec::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();

    for line in lines(markdown) {
        let level = line.text.bytes().take_while(|byte| *byte == b'#').count();

        if line.code.is_none() && !line.fence && level > 0 && line.text[level..].starts_with(' ') {
            let text = plain(line.text[level..].trim());
            let id = anchor(&text);
            let count = seen.entry(id.clone()).or_default();
            let id = match *count {
                0 => id,
                count => format!("{id}-{count}"),
            };

            *count += 1;
            found.push(Heading {
                level,
                id,
                text,
                body: String::new(),
            });
        } else if let Some(heading) = found.last_mut()
            && !line.fence
        {
            heading.body.push_str(&plain(line.text));
            heading.body.push('\n');
        }
    }

    found
}

/// The text of a line without the signs of Markdown.
pub(crate) fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;

    // `[text](target)` is only its text.
    while let Some(start) = rest.find("](") {
        let Some(end) = rest[start..].find(')') else {
            break;
        };
        let open = rest[..start].rfind('[').unwrap_or(start);

        out.push_str(&rest[..open]);
        out.push_str(rest.get(open + 1..start).unwrap_or_default());
        rest = &rest[start + end + 1..];
    }

    (out + rest).replace(['`', '*'], "")
}

/// The anchor of a heading, as GitHub writes it.
pub(crate) fn anchor(title: &str) -> String {
    title
        .trim()
        .to_lowercase()
        .chars()
        .filter(|letter| letter.is_alphanumeric() || matches!(letter, ' ' | '-' | '_'))
        .map(|letter| if letter == ' ' { '-' } else { letter })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(source: &str) -> String {
        let slugs = HashMap::from([(
            PathBuf::from("crates/ioc/guide/facades.md"),
            "facades".into(),
        )]);

        publish(source, Path::new("crates/http/guide/urls.md"), &slugs)
    }

    #[test]
    fn an_example_has_only_what_the_reader_needs() {
        let source =
            "```rust,no_run\n# use athenna::prelude::*;\n#\nlet x = 1;\n## [note]\n# Ok(())\n```";

        assert_eq!(page(source), "```rust\nlet x = 1;\n# [note]\n```\n");
    }

    #[test]
    fn a_comment_of_another_language_stays() {
        assert_eq!(
            page("```shell\n# Install it\nnpm ci\n```"),
            "```shell\n# Install it\nnpm ci\n```\n"
        );
    }

    #[test]
    fn the_table_of_contents_goes_and_the_other_lists_stay() {
        let source = "# URLs\n\n- [Introduction](#introduction)\n    - [Two](#two)\n\n## Introduction\n\n- [Two](#two)";

        assert_eq!(page(source), "# URLs\n\n## Introduction\n\n- [Two](#two)\n");
    }

    #[test]
    fn the_links_work_out_of_the_repository() {
        assert_eq!(
            page("See [facades](../../ioc/guide/facades.md#use) and [it](../src/lib.rs)."),
            "See [facades](https://rust.athenna.io/docs/facades.md#use) and \
             [it](https://github.com/AthennaIO/Rust/blob/develop/crates/http/src/lib.rs).\n"
        );
    }

    #[test]
    fn two_headings_with_one_name_have_two_anchors() {
        let found = headings("# A\n## The `x` one\ntext\n## The x one\n```rust\n# no\n```");

        assert_eq!(
            found
                .iter()
                .map(|heading| heading.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "the-x-one", "the-x-one-1"]
        );
        assert_eq!(found[1].body, "text\n");
        assert_eq!(found[2].body, "# no\n");
    }

    #[test]
    fn plain_text_has_no_markdown() {
        assert_eq!(plain("Use `a` or [the **b**](c.md#d)."), "Use a or the b.");
    }
}
