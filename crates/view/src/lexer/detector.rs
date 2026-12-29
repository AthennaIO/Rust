//! Finds the tag that starts a line and the first mustache statement of a line.

use super::options::{ClaimTag, Tags};
use super::text::is_js_whitespace;

/// A tag found at the start of a line, before its arguments are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RuntimeTag {
    pub(crate) name: String,
    pub(crate) block: bool,
    pub(crate) seekable: bool,
    pub(crate) no_new_line: bool,
    pub(crate) selfclosed: bool,
    pub(crate) escaped: bool,
    pub(crate) has_brace: bool,
    pub(crate) line: usize,
    /// The column after the name and up to two spaces, where `(` must be.
    pub(crate) col: usize,
}

/// A mustache statement or comment found in a line, before its content is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RuntimeMustache {
    /// The statement is a comment, `{{-- --}}`. `safe` and `escaped` are then false.
    pub(crate) is_comment: bool,
    /// The statement is `{{{ }}}`.
    pub(crate) safe: bool,
    /// The statement is preceded by `@`.
    pub(crate) escaped: bool,
    pub(crate) line: usize,
    /// The column of the first `{` in the template.
    pub(crate) col: usize,
    /// The index of the first `{` in the scanned content.
    pub(crate) real_col: usize,
}

/// Returns the tag that starts the content, when it is known or claimed.
///
/// It reads the content like the regex `^(\s*)(@{1,2})(!)?([a-zA-Z._]+)(\s{0,2})` of edge-lexer:
/// leading whitespace, one `@` or two for an escaped tag, an optional `!` for a self-closed tag,
/// the name and up to two whitespace chars.
pub(crate) fn get_tag(
    content: &[char],
    line: usize,
    col: usize,
    tags: &Tags,
    claim_tag: Option<&ClaimTag<'_>>,
) -> Option<RuntimeTag> {
    let mut index = count_while(content, 0, usize::MAX, is_js_whitespace);

    let ats = count_while(content, index, 2, |c| c == '@');
    if ats == 0 {
        return None;
    }
    index += ats;

    let selfclosed = content.get(index) == Some(&'!');
    if selfclosed {
        index += 1;
    }

    let name_length = count_while(content, index, usize::MAX, |c| {
        c.is_ascii_alphabetic() || c == '.' || c == '_'
    });
    if name_length == 0 {
        return None;
    }
    let name: String = content.get(index..index + name_length)?.iter().collect();
    index += name_length;

    index += count_while(content, index, 2, is_js_whitespace);

    let definition = match tags.get(&name) {
        Some(definition) => *definition,
        None => claim_tag.and_then(|claim| claim(&name))?,
    };

    let col = col + index;

    Some(RuntimeTag {
        name,
        block: definition.block,
        seekable: definition.seekable,
        no_new_line: definition.no_new_line,
        selfclosed,
        escaped: ats == 2,
        has_brace: definition.seekable && content.get(col) == Some(&'('),
        line,
        col,
    })
}

/// Returns the first mustache statement or comment of the content, when there is one.
///
/// `col` is the column of the content in its line.
pub(crate) fn get_mustache(content: &[char], line: usize, col: usize) -> Option<RuntimeMustache> {
    let index = content.windows(2).position(|pair| pair == ['{', '{'])?;
    let char_at = |offset: usize| content.get(index + offset).copied();

    let is_comment = char_at(2) == Some('-') && char_at(3) == Some('-');
    let safe = !is_comment && char_at(2) == Some('{');
    let escaped = !is_comment
        && index
            .checked_sub(1)
            .and_then(|before| content.get(before))
            .is_some_and(|c| *c == '@');

    Some(RuntimeMustache {
        is_comment,
        safe,
        escaped,
        line,
        col: col + index,
        real_col: index,
    })
}

/// Counts, from `start` and up to `max`, the chars that satisfy `predicate`.
fn count_while(content: &[char], start: usize, max: usize, predicate: fn(char) -> bool) -> usize {
    content
        .iter()
        .skip(start)
        .take(max)
        .take_while(|c| predicate(**c))
        .count()
}

/// Ported from `tests/detector.spec.ts` of edge-lexer: the detector is internal, so its tests
/// live here instead of in `tests/`. The runtime nodes of edge-lexer also carry the filename,
/// which the Rust tokenizer keeps in its options instead.
#[cfg(test)]
mod tests {
    use super::super::options::TagDefinition;
    use super::*;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    fn tags(name: &str, block: bool, seekable: bool) -> Tags {
        let definition = TagDefinition {
            block,
            seekable,
            no_new_line: false,
        };

        Tags::from([(name.to_string(), definition)])
    }

    fn tag(name: &str, (block, seekable): (bool, bool), col: usize) -> RuntimeTag {
        RuntimeTag {
            name: name.to_string(),
            block,
            seekable,
            no_new_line: false,
            selfclosed: false,
            escaped: false,
            has_brace: false,
            line: 1,
            col,
        }
    }

    fn get_tag_of(content: &str, tags: &Tags) -> Option<RuntimeTag> {
        get_tag(&chars(content), 1, 0, tags, None)
    }

    #[test]
    fn return_null_when_statement_isnt_starting_with_at() {
        assert_eq!(get_tag_of("hello world", &Tags::new()), None);
    }

    #[test]
    fn return_null_when_statement_has_at_but_in_between_the_text() {
        assert_eq!(get_tag_of("hello @world", &Tags::new()), None);
    }

    #[test]
    fn return_tag_node_when_does_starts_with_at() {
        let tags = tags("hello", false, true);

        assert_eq!(
            get_tag_of("@hello()", &tags),
            Some(RuntimeTag {
                has_brace: true,
                ..tag("hello", (false, true), 6)
            })
        );
    }

    #[test]
    fn computed_col_for_non_seekable_tags() {
        let tags = tags("hello", false, false);

        assert_eq!(
            get_tag_of("@hello", &tags),
            Some(tag("hello", (false, false), 6))
        );
    }

    #[test]
    fn ignore_whitespace_for_non_seekable_tags() {
        let tags = tags("hello", false, false);

        assert_eq!(
            get_tag_of("@hello   ", &tags),
            Some(tag("hello", (false, false), 8))
        );
    }

    #[test]
    fn detect_escaped_tags() {
        let tags = tags("hello", false, false);

        assert_eq!(
            get_tag_of("@@hello   ", &tags),
            Some(RuntimeTag {
                escaped: true,
                ..tag("hello", (false, false), 9)
            })
        );
    }

    #[test]
    fn detect_selfclosed_non_seekable_tags() {
        let tags = tags("hello", false, false);

        assert_eq!(
            get_tag_of("@!hello", &tags),
            Some(RuntimeTag {
                selfclosed: true,
                ..tag("hello", (false, false), 7)
            })
        );
    }

    #[test]
    fn do_not_include_special_chars_in_non_seekable_tag_names() {
        let tags = tags("hel", false, false);

        assert_eq!(
            get_tag_of("@hel-lo", &tags),
            Some(tag("hel", (false, false), 4))
        );
    }

    #[test]
    fn detect_name_for_seekable_tags() {
        let tags = tags("if", true, true);

        assert_eq!(
            get_tag_of("@if(username)", &tags),
            Some(RuntimeTag {
                has_brace: true,
                ..tag("if", (true, true), 3)
            })
        );
    }

    #[test]
    fn set_has_brace_to_false_when_seekable_tag_is_missing_the_brace() {
        let tags = tags("if", true, true);

        assert_eq!(get_tag_of("@if", &tags), Some(tag("if", (true, true), 3)));
    }

    #[test]
    fn collect_whitespace_in_front_of_the_tag() {
        let tags = tags("if", true, true);

        assert_eq!(
            get_tag_of("  @if(username)", &tags),
            Some(RuntimeTag {
                has_brace: true,
                ..tag("if", (true, true), 5)
            })
        );
    }

    #[test]
    fn collect_max_of_2_whitspaces_before_the_opening_brace() {
        let tags = tags("if", true, true);

        assert_eq!(
            get_tag_of("  @if  (username)", &tags),
            Some(RuntimeTag {
                has_brace: true,
                ..tag("if", (true, true), 7)
            })
        );
    }

    #[test]
    fn return_null_when_statement_doesnt_have_mustache_blocks() {
        assert_eq!(get_mustache(&chars("hello world"), 1, 0), None);
    }

    #[test]
    fn return_mustache_details_when_has_mustache_braces() {
        assert_eq!(
            get_mustache(&chars("Hello {{ username }}"), 1, 0),
            Some(RuntimeMustache {
                is_comment: false,
                safe: false,
                escaped: false,
                line: 1,
                col: 6,
                real_col: 6,
            })
        );
    }

    #[test]
    fn return_mustache_details_when_mustache_has_3_braces() {
        assert_eq!(
            get_mustache(&chars("Hello {{{ username }}}"), 1, 0),
            Some(RuntimeMustache {
                is_comment: false,
                safe: true,
                escaped: false,
                line: 1,
                col: 6,
                real_col: 6,
            })
        );
    }

    #[test]
    fn return_mustache_details_when_mustache_is_escaped() {
        assert_eq!(
            get_mustache(&chars("Hello @{{{ username }}}"), 1, 0),
            Some(RuntimeMustache {
                is_comment: false,
                safe: true,
                escaped: true,
                line: 1,
                col: 7,
                real_col: 7,
            })
        );
    }

    #[test]
    fn return_correct_col_when_mustache_is_in_between_the_content() {
        assert_eq!(
            get_mustache(&chars("Hello @{{{ username }}}"), 1, 8),
            Some(RuntimeMustache {
                is_comment: false,
                safe: true,
                escaped: true,
                line: 1,
                col: 15,
                real_col: 7,
            })
        );
    }

    // Not in edge-lexer.
    #[test]
    fn count_columns_in_chars() {
        let tags = tags("if", true, true);

        assert_eq!(
            get_tag_of("\u{FEFF}\u{3000}@if(café)", &tags),
            Some(RuntimeTag {
                has_brace: true,
                ..tag("if", (true, true), 5)
            })
        );
        assert_eq!(
            get_mustache(&chars("Née 😀 {{ name }}"), 2, 0).map(|mustache| mustache.col),
            Some(6)
        );
    }

    // Not in edge-lexer.
    #[test]
    fn ask_claim_tag_for_unknown_names_only() {
        let tags = tags("if", true, true);
        let claim = |name: &str| (name == "modal").then_some(TagDefinition::default());

        assert!(get_tag(&chars("@modal"), 1, 0, &tags, Some(&claim)).is_some());
        assert!(get_tag(&chars("@other"), 1, 0, &tags, Some(&claim)).is_none());
        assert!(get_tag(&chars("@@@if(x)"), 1, 0, &tags, Some(&claim)).is_none());
        assert!(get_tag(&chars("@!(x)"), 1, 0, &tags, Some(&claim)).is_none());
    }
}
