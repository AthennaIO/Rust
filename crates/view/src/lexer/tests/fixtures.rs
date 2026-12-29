//! Ported from `tests/fixtures.spec.ts` of edge-lexer 6.0.5.
//!
//! Each fixture of `fixtures/index.ts` is one test.

#![allow(clippy::unwrap_used)]

use super::common::{dedent, escaped_tag, mustache, raw, selfclosed_tag, tag, tokenize};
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
fn fixture_block_tag() {
    let template = dedent(
        "@if(username)
@endif",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(tokens, vec![tag("if", "username", (1, 4), (1, 13), vec![])]);
}

#[test]
fn fixture_multiline_opening_tag_statement() {
    let template = dedent(
        "@if(
  username
)
@endif",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![tag("if", "\nusername\n", (1, 4), (3, 1), vec![])]
    );
}

#[test]
fn fixture_inline_tag() {
    let template = dedent("@include('header')");

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![tag("include", "'header'", (1, 9), (1, 18), vec![])]
    );
}

#[test]
fn fixture_multiline_inline_tag() {
    let template = dedent(
        "@include(
  'header'
)",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![tag("include", "\n'header'\n", (1, 9), (3, 1), vec![])]
    );
}

#[test]
fn fixture_selfclosed_tag() {
    let template = dedent("@!if(username)");

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![selfclosed_tag("if", "username", (1, 5), (1, 14))]
    );
}

#[test]
fn fixture_escaped_tag() {
    let template = dedent(
        "@@if(username)
    @endif",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![escaped_tag("if", "username", (1, 5), (1, 14), vec![])]
    );
}

#[test]
fn fixture_mustache() {
    let template = dedent("{{ username }}");

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![mustache(
            MustacheKind::Mustache,
            " username ",
            (1, 2),
            (1, 14)
        )]
    );
}

#[test]
fn fixture_multiline_mustache() {
    let template = dedent(
        "{{
username
}}",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![mustache(
            MustacheKind::Mustache,
            "\nusername\n",
            (1, 2),
            (3, 2)
        )]
    );
}

#[test]
fn fixture_complex_multiline_mustache() {
    let template = dedent(
        "Your friends are {{
  users.map((user) => {
    return user.username
  }).join(',')
}}",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Your friends are ", 1),
            mustache(
                MustacheKind::Mustache,
                "\nusers.map((user) => {\n  return user.username\n}).join(',')\n",
                (1, 19),
                (5, 2)
            ),
        ]
    );
}

#[test]
fn fixture_escaped_mustache() {
    let template = dedent("@{{ username }}");

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![mustache(
            MustacheKind::EscapedMustache,
            " username ",
            (1, 3),
            (1, 15)
        )]
    );
}
