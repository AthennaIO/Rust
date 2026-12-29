//! Ported from `tests/tokenizer_comment.spec.ts` of edge-lexer 6.0.5.

#![allow(clippy::unwrap_used)]

use super::common::{comment, dedent, mustache, newline, raw, tag, tokenize};
use crate::lexer::{MustacheKind, TagDefinition, Tags};

/// The tags of the spec.
fn tags_def() -> Tags {
    Tags::from([
        (
            "if".to_string(),
            TagDefinition {
                block: true,
                seekable: true,
                ..Default::default()
            },
        ),
        (
            "else".to_string(),
            TagDefinition {
                block: false,
                seekable: false,
                ..Default::default()
            },
        ),
        (
            "include".to_string(),
            TagDefinition {
                block: false,
                seekable: true,
                ..Default::default()
            },
        ),
    ])
}

#[test]
fn process_block_level_comments() {
    let template = dedent(
        "
    {{-- This is a comment --}}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![comment(" This is a comment ", (1, 4), (1, 27))]
    );
}

#[test]
fn process_block_level_comments_spanned_to_multiple_lines() {
    let template = dedent(
        "
    {{--
       This is a comment
    --}}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![comment("\n   This is a comment\n", (1, 4), (3, 4))]
    );
}

#[test]
fn process_inline_comments_with_text() {
    let template = dedent(
        "
    Hello {{-- This is inline comment --}}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            comment(" This is inline comment ", (1, 10), (1, 38)),
        ]
    );
}

#[test]
fn process_inline_comments_with_mustache() {
    let template = dedent(
        "
    {{ username }} {{-- This is an inline comment --}}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            mustache(MustacheKind::Mustache, " username ", (1, 2), (1, 14)),
            raw(" ", 1),
            comment(" This is an inline comment ", (1, 19), (1, 50)),
        ]
    );
}

#[test]
fn process_inline_comments_spanning_over_multiple_lines_with_mustache() {
    let template = dedent(
        "
    {{ username }} {{--
      This is an inline comment
    --}}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            mustache(MustacheKind::Mustache, " username ", (1, 2), (1, 14)),
            raw(" ", 1),
            comment("\n  This is an inline comment\n", (1, 19), (3, 4)),
        ]
    );
}

#[test]
fn process_inline_comments_surrounded_by_interpolation_braces() {
    let template = dedent(
        "
    {{ username }} {{-- This is an inline comment --}} {{ age }}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            mustache(MustacheKind::Mustache, " username ", (1, 2), (1, 14)),
            raw(" ", 1),
            comment(" This is an inline comment ", (1, 19), (1, 50)),
            raw(" ", 1),
            mustache(MustacheKind::Mustache, " age ", (1, 53), (1, 60)),
        ]
    );
}

#[test]
fn process_inline_comments_spanning_over_multiple_lines_surrounded_by_interpolation_braces() {
    let template = dedent(
        "
    {{ username }} {{--
      This is an inline comment
    --}} {{ age }}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            mustache(MustacheKind::Mustache, " username ", (1, 2), (1, 14)),
            raw(" ", 1),
            comment("\n  This is an inline comment\n", (1, 19), (3, 4)),
            raw(" ", 3),
            mustache(MustacheKind::Mustache, " age ", (3, 7), (3, 14)),
        ]
    );
}

#[test]
fn process_inline_comments_surrounded_by_text() {
    let template = dedent(
        "
    Hello {{-- This is inline comment --}} world
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            comment(" This is inline comment ", (1, 10), (1, 38)),
            raw(" world", 1),
        ]
    );
}

#[test]
fn process_inline_comments_spanning_over_multiple_lines_surrounded_by_text() {
    let template = dedent(
        "
    Hello {{--
      This is inline comment
    --}} world
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            comment("\n  This is inline comment\n", (1, 10), (3, 4)),
            raw(" world", 3),
        ]
    );
}

#[test]
fn disallow_inline_comments_with_tags() {
    let template = dedent(
        "
    @if(username) {{-- This is a comment --}}
    @endif
    ",
    );

    let error = tokenize(&template, &tags_def()).unwrap_err();

    assert_eq!(
        error.to_string(),
        "Unexpected token \" {{-- This is a comment --}}\""
    );
}

#[test]
fn shrink_newlines_after_block_level_comments() {
    let template = dedent(
        "
    {{-- This is a comment --}}
    Hello world
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            comment(" This is a comment ", (1, 4), (1, 27)),
            newline(1),
            raw("Hello world", 2),
        ]
    );
}

#[test]
fn do_not_shrink_newlines_for_inline_comments() {
    let template = dedent(
        "
    Hey {{-- This is a comment --}}
    Hello world
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hey ", 1),
            comment(" This is a comment ", (1, 8), (1, 31)),
            newline(1),
            raw("Hello world", 2),
        ]
    );
}

#[test]
fn do_not_shrink_newlines_for_inline_comments_when_raw_text_is_after_the_comment() {
    let template = dedent(
        "
    {{-- This is a comment --}} Hey
    Hello world
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            comment(" This is a comment ", (1, 4), (1, 27)),
            raw(" Hey", 1),
            newline(1),
            raw("Hello world", 2),
        ]
    );
}

#[test]
fn do_not_shrink_newlines_when_comment_is_next_to_an_interpolation_brace() {
    let template = dedent(
        "
    {{-- This is a comment --}} {{ username }}
    Hello world
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            comment(" This is a comment ", (1, 4), (1, 27)),
            raw(" ", 1),
            mustache(MustacheKind::Mustache, " username ", (1, 30), (1, 42)),
            newline(1),
            raw("Hello world", 2),
        ]
    );
}

#[test]
fn do_not_shrink_newlines_when_comment_spanned_over_multiple_lines_after_interpolation_brace() {
    let template = dedent(
        "
    {{ username }} {{--
      This is an inline comment
    --}}
    {{ age }}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            mustache(MustacheKind::Mustache, " username ", (1, 2), (1, 14)),
            raw(" ", 1),
            comment("\n  This is an inline comment\n", (1, 19), (3, 4)),
            newline(3),
            mustache(MustacheKind::Mustache, " age ", (4, 2), (4, 9)),
        ]
    );
}

#[test]
fn do_shrink_comment_spanned_over_multiple_lines() {
    let template = dedent(
        "
    {{--
      This is an inline comment
    --}}
    {{ age }}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            comment("\n  This is an inline comment\n", (1, 4), (3, 4)),
            newline(3),
            mustache(MustacheKind::Mustache, " age ", (4, 2), (4, 9)),
        ]
    );
}

#[test]
fn do_not_shrink_newlines_when_comment_spanned_over_multiple_lines_after_raw_text() {
    let template = dedent(
        "
    Hello {{--
      This is an inline comment
    --}}
    {{ age }}
    ",
    );
    let template_with_raw_text_around = dedent(
        "
    Hello {{--
      This is an inline comment
    --}}
    world
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            comment("\n  This is an inline comment\n", (1, 10), (3, 4)),
            newline(3),
            mustache(MustacheKind::Mustache, " age ", (4, 2), (4, 9)),
        ]
    );

    let tokenizer1_tokens = tokenize(&template_with_raw_text_around, &tags_def()).unwrap();

    assert_eq!(
        tokenizer1_tokens,
        vec![
            raw("Hello ", 1),
            comment("\n  This is an inline comment\n", (1, 10), (3, 4)),
            newline(3),
            raw("world", 4),
        ]
    );
}

#[test]
fn do_not_emit_newline_when_firstline_is_a_comment() {
    let template = dedent(
        "
    {{-- This is a comment --}}
    @if(username)
    @endif
    Hello world
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            comment(" This is a comment ", (1, 4), (1, 27)),
            tag("if", "username", (2, 4), (2, 13), vec![]),
            newline(3),
            raw("Hello world", 4),
        ]
    );
}
