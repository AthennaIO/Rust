//! Ported from `tests/utils.spec.ts` of edge-lexer 6.0.5.
//!
//! The `isTag`, `isEscapedTag`, `isMustache`, `isSafeMustache`, `isEscapedMustache` and
//! `getLineAndColumn` functions of edge-lexer are methods of [`Token`] here.

use super::common::{FILENAME, loc, newline, raw};
use crate::lexer::{
    MustacheKind, MustacheProps, MustacheToken, TagKind, TagProps, TagToken, Token,
};

/// The self-closed `include` tag of the spec, at line 1 from column 0 to 20.
fn include_tag(kind: TagKind) -> Token {
    Token::Tag(TagToken {
        kind,
        properties: TagProps {
            name: "include".to_string(),
            js_arg: String::new(),
            selfclosed: true,
        },
        loc: loc((1, 0), (1, 20)),
        children: Vec::new(),
        filename: FILENAME.to_string(),
    })
}

/// A mustache with an empty expression, from `start` to line 1 column 20.
fn empty_mustache(kind: MustacheKind, start: (usize, usize)) -> Token {
    Token::Mustache(MustacheToken {
        kind,
        properties: MustacheProps::default(),
        loc: loc(start, (1, 20)),
        filename: FILENAME.to_string(),
    })
}

#[test]
fn return_true_when_token_type_is_a_tag_with_a_given_name() {
    assert!(include_tag(TagKind::Tag).is_tag_named("include"));
}

#[test]
fn return_false_when_token_type_is_a_tag_with_different_name() {
    assert!(!include_tag(TagKind::Tag).is_tag_named("layout"));
}

#[test]
fn return_false_when_token_type_is_not_a_tag() {
    assert!(!raw("", 1).is_tag_named("layout"));
}

#[test]
fn return_true_when_token_type_is_an_escaped_tag() {
    assert!(include_tag(TagKind::EscapedTag).is_escaped_tag());
}

// Named "return true when token type is not an escaped tag" in edge-lexer.
#[test]
fn return_false_when_token_type_is_not_an_escaped_tag() {
    assert!(!include_tag(TagKind::Tag).is_escaped_tag());
}

#[test]
fn return_true_when_token_type_is_a_mustache_tag() {
    assert!(empty_mustache(MustacheKind::EscapedMustache, (1, 0)).is_mustache());
}

#[test]
fn return_false_when_token_type_is_not_a_mustache_tag() {
    assert!(!raw("", 1).is_mustache());
}

#[test]
fn return_true_when_token_type_is_a_safe_mustache_tag() {
    assert!(empty_mustache(MustacheKind::SafeMustache, (1, 0)).is_safe_mustache());
}

#[test]
fn return_false_when_token_type_is_not_a_safe_mustache_tag() {
    assert!(!empty_mustache(MustacheKind::Mustache, (1, 0)).is_safe_mustache());
}

#[test]
fn return_true_when_token_type_is_an_escaped_mustache_tag() {
    assert!(empty_mustache(MustacheKind::EscapedMustache, (1, 0)).is_escaped_mustache());
}

#[test]
fn return_false_when_token_type_is_not_an_escaped_mustache_tag() {
    assert!(!empty_mustache(MustacheKind::Mustache, (1, 0)).is_escaped_mustache());
}

#[test]
fn return_line_and_column_for_a_tag_token() {
    assert_eq!(include_tag(TagKind::Tag).line_and_column(), (1, 0));
}

#[test]
fn return_line_and_column_for_a_mustache_token() {
    let mustache = empty_mustache(MustacheKind::EscapedMustache, (1, 5));

    assert_eq!(mustache.line_and_column(), (1, 5));
}

#[test]
fn return_line_and_column_for_a_raw_token() {
    assert_eq!(raw("", 1).line_and_column(), (1, 0));
}

#[test]
fn return_line_and_column_for_a_newline_token() {
    assert_eq!(newline(1).line_and_column(), (1, 0));
}
