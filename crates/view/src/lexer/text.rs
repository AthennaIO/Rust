//! Small text helpers that reproduce the JavaScript string operations used by edge-lexer.
//!
//! The lexer works on lines as slices of `char`, so every index and column counts chars
//! and no slice can split a UTF-8 sequence.

/// Returns true for the chars that JavaScript matches with `\s` and removes with `trim()`.
///
/// It differs from [`char::is_whitespace`]: JavaScript includes U+FEFF (byte order mark)
/// and excludes U+0085 (next line).
pub(crate) fn is_js_whitespace(c: char) -> bool {
    let line_terminator = matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let control = matches!(c, '\t' | '\u{000B}' | '\u{000C}' | '\u{FEFF}');
    let space_separator = matches!(c, ' ' | '\u{00A0}' | '\u{1680}' | '\u{202F}' | '\u{205F}')
        || matches!(c, '\u{2000}'..='\u{200A}' | '\u{3000}');

    line_terminator || control || space_separator
}

/// Removes the JavaScript whitespace from both ends, like `String.prototype.trim()`.
pub(crate) fn trim(chars: &[char]) -> &[char] {
    let start = chars
        .iter()
        .position(|c| !is_js_whitespace(*c))
        .unwrap_or(chars.len());
    let end = chars
        .iter()
        .rposition(|c| !is_js_whitespace(*c))
        .map_or(start, |index| index + 1);

    chars.get(start..end).unwrap_or_default()
}

/// Returns true when the chars are empty or only JavaScript whitespace.
pub(crate) fn is_blank(chars: &[char]) -> bool {
    chars.iter().all(|c| is_js_whitespace(*c))
}

/// Returns the chars from `start` to the end, like `string.slice(start)`.
pub(crate) fn tail(chars: &[char], start: usize) -> &[char] {
    chars.get(start..).unwrap_or_default()
}

/// Returns the chars before `end`, like `string.slice(0, end)`.
pub(crate) fn head(chars: &[char], end: usize) -> &[char] {
    chars.get(..end).unwrap_or(chars)
}

/// Splits a template into lines like `template.split(/\r\n|\r|\n/)`.
///
/// Unlike [`str::lines`], a lone `\r` also ends a line and a trailing line break
/// yields a last empty line, so an empty template has one empty line.
pub(crate) fn split_lines(template: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = template.char_indices().peekable();

    while let Some((index, c)) = chars.next() {
        if c != '\n' && c != '\r' {
            continue;
        }

        lines.push(template.get(start..index).unwrap_or_default());
        start = index + 1;

        if c == '\r' && chars.next_if(|(_, next)| *next == '\n').is_some() {
            start += 1;
        }
    }

    lines.push(template.get(start..).unwrap_or_default());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    #[test]
    fn split_lines_like_javascript() {
        assert_eq!(split_lines(""), vec![""]);
        assert_eq!(split_lines("a\nb"), vec!["a", "b"]);
        assert_eq!(split_lines("a\r\nb\rc\n"), vec!["a", "b", "c", ""]);
        assert_eq!(split_lines("\n\r\n"), vec!["", "", ""]);
        assert_eq!(split_lines("née\r\n😀"), vec!["née", "😀"]);
    }

    #[test]
    fn trim_like_javascript() {
        assert_eq!(trim(&chars("  a b \t")), chars("a b").as_slice());
        assert_eq!(trim(&chars("\u{FEFF}a\u{3000}")), chars("a").as_slice());
        assert_eq!(trim(&chars("\u{0085}a")), chars("\u{0085}a").as_slice());
        assert!(trim(&chars("   ")).is_empty());
        assert!(is_blank(&chars(" \t ")));
        assert!(!is_blank(&chars(" ~ ")));
    }

    #[test]
    fn slice_without_panicking() {
        let text = chars("café");

        assert_eq!(tail(&text, 1), chars("afé").as_slice());
        assert!(tail(&text, 10).is_empty());
        assert_eq!(head(&text, 2), chars("ca").as_slice());
        assert_eq!(head(&text, 10), text.as_slice());
    }
}
