//! A comment stays when it says what the code cannot show. These rules catch what a program
//! can measure: its size, a date, a divider and old code.

use super::finding::Rule;
use super::source::Comment;
use super::{Findings, Settings, Source};

pub(super) fn check(source: &Source, settings: &Settings, findings: &mut Findings) {
    for comment in &source.comments {
        if comment
            .lines
            .iter()
            .any(|line| line.starts_with("athenna-allow"))
        {
            continue;
        }

        check_comment(comment, settings, findings);
    }

    for doc in &source.docs {
        let text = prose(&doc.lines);
        let size = text.iter().filter(|line| !line.is_empty()).count();

        if size > settings.doc_lines {
            let message = format!(
                "{size} lines of description, and the limit is {}",
                settings.doc_lines
            );

            findings.add(Rule::CommentTooLong, doc.line, message);
        }

        check_history(&text, doc.line, findings);
    }
}

fn check_comment(comment: &Comment, settings: &Settings, findings: &mut Findings) {
    if is_code(&comment.lines) {
        findings.add(
            Rule::CommentedCode,
            comment.line,
            "this comment is code".to_string(),
        );

        return;
    }

    let size = comment.lines.iter().filter(|line| !line.is_empty()).count();

    if size > settings.comment_lines {
        let message = format!(
            "{size} lines of comment, and the limit is {}",
            settings.comment_lines
        );

        findings.add(Rule::CommentTooLong, comment.line, message);
    }

    if comment.lines.iter().any(|line| is_divider(line)) {
        findings.add(
            Rule::CommentDivider,
            comment.line,
            "this comment only draws a line".to_string(),
        );
    }

    check_history(&comment.lines, comment.line, findings);
}

fn check_history(lines: &[String], line: usize, findings: &mut Findings) {
    let text = without_quotes(&lines.join(" "));

    if let Some(word) = text
        .split_whitespace()
        .find(|word| is_date(word) || is_task(word))
    {
        let word = word.trim_matches(|char: char| char.is_ascii_punctuation() && char != '#');

        findings.add(
            Rule::CommentWithHistory,
            line,
            format!("this comment has `{word}`"),
        );
    }
}

/// The lines of a description without its examples and its tables.
pub(super) fn prose(lines: &[String]) -> Vec<String> {
    let mut in_example = false;

    lines
        .iter()
        .filter(|line| {
            let fence = line.starts_with("```");

            in_example ^= fence;

            !fence && !in_example && !line.starts_with('|') && !line.starts_with('#')
        })
        .cloned()
        .collect()
}

/// The text without what is between quotes or backticks, which is an example of a value.
pub(super) fn without_quotes(text: &str) -> String {
    let parts = text.split(['`', '"']);

    parts.step_by(2).collect::<Vec<_>>().join(" ")
}

/// A day: `2027-01-31`, `31/01/2027` or `31/01`.
fn is_date(word: &str) -> bool {
    let word = word.trim_matches(|char: char| !char.is_ascii_digit());

    // The day zero of every computer is not the story of a change.
    if word == "1970-01-01" {
        return false;
    }

    let sizes = |separator: char| -> Vec<usize> {
        let parts = word.split(separator);

        parts
            .map(|part| {
                if part.bytes().all(|byte| byte.is_ascii_digit()) {
                    part.len()
                } else {
                    0
                }
            })
            .collect()
    };

    sizes('-') == [4, 2, 2] || matches!(sizes('/')[..], [2, 2] | [2, 2, 2] | [2, 2, 4])
}

/// The number of a task or of a pull request: `#123`.
fn is_task(word: &str) -> bool {
    let word = word.trim_matches(|char: char| char.is_ascii_punctuation() && char != '#');

    word.strip_prefix('#').is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn is_divider(line: &str) -> bool {
    let longest = line
        .as_bytes()
        .chunk_by(|a, b| a == b && b"-=*#~_/".contains(a))
        .map(<[u8]>::len)
        .max();

    longest.is_some_and(|length| length >= 5)
}

/// Whether the comment is valid Rust that does something, and not a sentence.
fn is_code(lines: &[String]) -> bool {
    let text = lines.join("\n");
    let ends_as_code = lines.iter().any(|line| line.ends_with([';', '{', '}']));

    ends_as_code
        && text.contains(['(', '=', '{'])
        && syn::parse_str::<syn::Block>(&format!("{{{text}\n}}"))
            .is_ok_and(|block| !block.stmts.is_empty())
}
