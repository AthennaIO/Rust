//! Scans the arguments of a tag or the expression of a mustache until its closing pattern.

use super::text::{is_blank, tail};
use super::token::Position;

/// Collects chars, possibly over many lines, until a closing pattern such as `)` or `}}`.
///
/// It counts the pair of chars to tolerate, such as `(` and `)`, so that `(2 + 2) * 3)` closes
/// at the last `)`. The pattern only closes the scan while the count is 0, and the count can go
/// below 0 when a closing char shows up without its opening one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Scanner {
    pattern: Vec<char>,
    tolerate_lhs: char,
    tolerate_rhs: char,
    toleration_count: isize,
    /// True once the closing pattern was found.
    pub(crate) closed: bool,
    /// The chars read before the closing pattern.
    pub(crate) matched: String,
    /// The index of the last chunk right after the closing pattern, once closed.
    left_over_start: usize,
    /// The current line, and the column after the closing pattern once closed.
    pub(crate) loc: Position,
}

impl Scanner {
    /// Creates a scanner that looks for `pattern`, starting at `line` and `col`.
    pub(crate) fn new(pattern: &str, tolerate: (char, char), line: usize, col: usize) -> Self {
        Self {
            pattern: pattern.chars().collect(),
            tolerate_lhs: tolerate.0,
            tolerate_rhs: tolerate.1,
            toleration_count: 0,
            closed: false,
            matched: String::new(),
            left_over_start: 0,
            loc: Position { line, col },
        }
    }

    /// Scans a chunk of chars.
    ///
    /// A chunk that is exactly a line break moves to the next line. A blank chunk is ignored.
    pub(crate) fn scan(&mut self, chunk: &[char]) {
        if chunk == ['\n'] {
            self.loc.line += 1;
            self.loc.col = 0;
            self.matched.push('\n');
            return;
        }

        if is_blank(chunk) {
            return;
        }

        let mut iterations = 0;

        while let Some(&c) = chunk.get(iterations) {
            if self.toleration_count == 0 && self.matches_pattern(chunk, iterations) {
                iterations += self.pattern.len();
                self.closed = true;
                break;
            }

            if c == self.tolerate_lhs {
                self.toleration_count += 1;
            }

            if c == self.tolerate_rhs {
                self.toleration_count -= 1;
            }

            self.matched.push(c);
            iterations += 1;
        }

        if self.closed {
            self.loc.col += iterations;
            self.left_over_start = iterations;
        }
    }

    /// Returns the chars after the closing pattern in `chunk`, the chunk that closed the scan.
    ///
    /// The chars are borrowed instead of copied, so a line with many statements is read in
    /// linear time.
    pub(crate) fn left_over<'c>(&self, chunk: &'c [char]) -> &'c [char] {
        tail(chunk, self.left_over_start)
    }

    /// Returns true when the pattern starts at `index` of the chunk.
    fn matches_pattern(&self, chunk: &[char], index: usize) -> bool {
        chunk.get(index..index + self.pattern.len()) == Some(self.pattern.as_slice())
    }
}

/// Ported from `tests/scanner.spec.ts` of edge-lexer: [`Scanner`] is internal, so its tests live
/// here instead of in `tests/`.
#[cfg(test)]
mod tests {
    use super::*;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    #[test]
    fn scan_characters_till_end_of_a_pattern() {
        let mut scanner = Scanner::new(")", ('(', ')'), 1, 0);
        let chunk = chars("username)");
        scanner.scan(&chunk);

        assert!(scanner.closed);
        assert_eq!(scanner.matched, "username");
        assert!(scanner.left_over(&chunk).is_empty());
    }

    #[test]
    fn scan_characters_till_end_of_a_pattern_with_tolerations() {
        let mut scanner = Scanner::new(")", ('(', ')'), 1, 0);
        let chunk = chars("(2 + 2) * 3)");
        scanner.scan(&chunk);

        assert!(scanner.closed);
        assert_eq!(scanner.matched, "(2 + 2) * 3");
        assert!(scanner.left_over(&chunk).is_empty());
    }

    #[test]
    fn scan_characters_and_return_left_over_after_the_match() {
        let mut scanner = Scanner::new(")", ('(', ')'), 1, 0);
        let chunk = chars("(2 + 2) * 3) is 12");
        scanner.scan(&chunk);

        assert!(scanner.closed);
        assert_eq!(scanner.matched, "(2 + 2) * 3");
        assert_eq!(scanner.left_over(&chunk), chars(" is 12"));
    }

    #[test]
    fn return_null_when_unable_to_find_closing_pattern() {
        let mut scanner = Scanner::new(")", ('(', ')'), 1, 0);
        scanner.scan(&chars("(2 + 2) * 3"));

        assert!(!scanner.closed);
    }

    #[test]
    fn scan_multiple_times_unless_closing_pattern_matches() {
        let mut scanner = Scanner::new(")", ('(', ')'), 1, 0);
        scanner.scan(&chars("(2 + 2)"));
        scanner.scan(&chars(" * 3"));

        let chunk = chars(") is 12");
        scanner.scan(&chunk);

        assert!(scanner.closed);
        assert_eq!(scanner.matched, "(2 + 2) * 3");
        assert_eq!(scanner.left_over(&chunk), chars(" is 12"));
    }

    #[test]
    fn scan_for_pair_of_ending_patterns() {
        let mut scanner = Scanner::new("}}", ('{', '}'), 1, 0);
        let chunk = chars(" username }}");
        scanner.scan(&chunk);

        assert!(scanner.closed);
        assert_eq!(scanner.matched, " username ");
        assert!(scanner.left_over(&chunk).is_empty());
    }

    #[test]
    fn tolerate_when_scaning_for_ending_pairs() {
        let mut scanner = Scanner::new("}}", ('{', '}'), 1, 0);
        let chunk = chars(" {username} }}");
        scanner.scan(&chunk);

        assert!(scanner.closed);
        assert_eq!(scanner.matched, " {username} ");
        assert!(scanner.left_over(&chunk).is_empty());
    }

    #[test]
    fn return_null_when_ending_pairs_are_not_matched() {
        let mut scanner = Scanner::new("}}}", ('{', '}'), 1, 0);
        scanner.scan(&chars(" {username} }}"));

        assert!(!scanner.closed);
    }

    #[test]
    fn work_fine_when_ending_patterns_are_mixed_in_multiple_lines() {
        // The lines of the dedented template of edge-lexer. The test scans the last two.
        let lines = ["{{", "  {username", "}}}"];

        let mut scanner = Scanner::new("}}", ('{', '}'), 1, 0);
        let last_chunk = chars(lines[2]);
        scanner.scan(&chars(lines[1]));
        scanner.scan(&last_chunk);

        assert!(scanner.closed);
        assert_eq!(scanner.matched, "  {username}");
        assert!(scanner.left_over(&last_chunk).is_empty());
    }

    // Not in edge-lexer.
    #[test]
    fn count_columns_in_chars() {
        let mut scanner = Scanner::new("}}", ('{', '}'), 1, 2);
        let chunk = chars(" café 😀 }} end");
        scanner.scan(&chunk);

        assert!(scanner.closed);
        assert_eq!(scanner.matched, " café 😀 ");
        assert_eq!(scanner.left_over(&chunk), chars(" end"));
        assert_eq!(
            scanner.loc,
            Position {
                line: 1,
                col: 2 + 10
            }
        );
    }
}
