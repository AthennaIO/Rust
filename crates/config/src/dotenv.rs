//! The reader of `.env` files.
//!
//! `dotenvy`, the usual crate in Rust, reads `$` as the start of a variable and refuses
//! spaces without quotes. So a password such as `pa$word` lost its end, and a value with
//! spaces and no quotes did not load. This reader keeps both as they are.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;

/// The spaces of a `.env` file. `\s` in Rust has others, and not the byte order mark.
///
/// `\r` stands for the separators of lines and paragraphs of Unicode, as explained in
/// [`parse()`].
const SPACE: &str =
    r"[\t\n\x0B\x0C\r \x{00A0}\x{1680}\x{2000}-\x{200A}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

/// A variable of the file: an optional `export`, the name, `=` or `:`, the value, in quotes
/// or not, and an optional comment.
static LINE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let pattern = format!(
        r#"(?mR)^{s}*(?:export{s}+)?([A-Za-z0-9_.-]+)(?:{s}*={s}*?|:{s}+?)({s}*'(?:\\'|[^'])*'|{s}*"(?:\\"|[^"])*"|{s}*`(?:\\`|[^`])*`|[^#\n]+)?{s}*(?:#[^\n\r]*)?$"#,
        s = SPACE
    );

    Regex::new(&pattern).ok()
});

/// Read the variables of a `.env` file. A name that repeats keeps the last value.
///
/// A line also ends at `U+2028` and `U+2029`, and the regular expressions of Rust end it
/// only at `\n` and `\r`. Every `\r` becomes `\n` first, so `\r` is free: the two
/// separators become `\r` while the expression runs, and come back in the values.
pub(crate) fn parse(text: &str) -> IndexMap<String, String> {
    let mut variables = IndexMap::new();
    let Some(line) = LINE.as_ref() else {
        return variables;
    };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let separators: Vec<char> = text
        .chars()
        .filter(|letter| matches!(letter, '\u{2028}' | '\u{2029}'))
        .collect();
    let text = text.replace(['\u{2028}', '\u{2029}'], "\r");

    for found in line.captures_iter(&text) {
        let (Some(name), value) = (found.get(1), found.get(2)) else {
            continue;
        };
        let value = value.map_or(String::new(), |value| match separators.is_empty() {
            true => value.as_str().to_string(),
            false => {
                let before = text[..value.start()].matches('\r').count();

                restore(value.as_str(), &separators[before.min(separators.len())..])
            }
        });
        let value = trim(&value);
        let quote = value.chars().next();
        let mut value = unquote(value);

        if quote == Some('"') {
            value = value.replace("\\n", "\n").replace("\\r", "\r");
        }

        variables.insert(name.as_str().to_string(), value);
    }

    variables
}

/// Put back the separators that became `\r`, in their order.
fn restore(value: &str, separators: &[char]) -> String {
    let mut separators = separators.iter();

    value
        .chars()
        .map(|letter| match letter {
            '\r' => separators.next().copied().unwrap_or(letter),
            _ => letter,
        })
        .collect()
}

/// Remove the spaces at both ends, the byte order mark included.
fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

fn is_space(letter: char) -> bool {
    matches!(
        letter,
        '\t' | '\n' | '\x0B' | '\x0C' | '\r' | ' ' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// Remove the quotes around a value, when it starts and ends with the same one.
///
/// A line inside the value counts too: a quote that starts a line is removed with the last
/// same quote that ends a line after it. A line also ends at `U+2028` and `U+2029`, which a
/// value without quotes may have.
fn unquote(value: &str) -> String {
    let letters: Vec<char> = value.chars().collect();
    let ends_line = |letter: char| matches!(letter, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let mut result = String::with_capacity(value.len());
    let mut at = 0;

    while at < letters.len() {
        let starts_line = at == 0 || ends_line(letters[at - 1]);
        let quote = letters[at];

        if starts_line && matches!(quote, '\'' | '"' | '`') {
            let close = (at + 1..letters.len()).rev().find(|&end| {
                letters[end] == quote && letters.get(end + 1).is_none_or(|&next| ends_line(next))
            });

            if let Some(close) = close {
                result.extend(&letters[at + 1..close]);
                at = close + 1;
                continue;
            }
        }

        result.push(quote);
        at += 1;
    }

    result
}

#[cfg(test)]
mod tests {
    use super::parse;

    fn read(text: &str) -> Vec<(String, String)> {
        parse(text).into_iter().collect()
    }

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_string(), value.to_string())
    }

    #[test]
    fn keeps_the_dollar_signs_and_the_spaces() {
        assert_eq!(
            read("PASSWORD=pa$word\nPHONE=+99 9999 9999\nPRICE=a$$b"),
            [
                pair("PASSWORD", "pa$word"),
                pair("PHONE", "+99 9999 9999"),
                pair("PRICE", "a$$b"),
            ]
        );
    }

    #[test]
    fn reads_quotes_comments_and_lines() {
        let text = "\u{FEFF}# comment\nexport A='x # y'\nB=\"one\\ntwo\"\nC=value # note\nD: e\nE=\nF=`multi\nline`\r\nB=last";

        assert_eq!(
            read(text),
            [
                pair("A", "x # y"),
                pair("B", "last"),
                pair("C", "value"),
                pair("D", "e"),
                pair("E", ""),
                pair("F", "multi\nline"),
            ]
        );
    }

    #[test]
    fn a_hash_without_quotes_starts_a_comment() {
        assert_eq!(read("HASH=abc#def"), [pair("HASH", "abc")]);
    }
}
