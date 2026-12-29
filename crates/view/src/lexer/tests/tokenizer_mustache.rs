//! Ported from `tests/tokenizer_mustache.spec.ts` of edge-lexer 6.0.5.

#![allow(clippy::unwrap_used)]

use super::common::{dedent, mustache, newline, raw, tokenize};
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
fn process_mustache_blocks() {
    let template = "Hello {{ username }}";

    let tokens = tokenize(template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            mustache(MustacheKind::Mustache, " username ", (1, 8), (1, 20)),
        ]
    );
}

#[test]
fn process_mustache_blocks_with_text_around_it() {
    let template = "Hello {{ username }}!";

    let tokens = tokenize(template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            mustache(MustacheKind::Mustache, " username ", (1, 8), (1, 20)),
            raw("!", 1),
        ]
    );
}

#[test]
fn parse_multiline_mustache() {
    let template = dedent(
        "List of users are {{
      users.map((user) => {
        return user.username
      }).join(', ')
    }}.",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("List of users are ", 1),
            mustache(
                MustacheKind::Mustache,
                "\n  users.map((user) => {\n    return user.username\n  }).join(', ')\n",
                (1, 20),
                (5, 2)
            ),
            raw(".", 5),
        ]
    );
}

#[test]
fn allow_safe_mustache() {
    let template = dedent(
        "List of users are {{{
      users.map((user) => {
        return user.username
      }).join(', ')
    }}}.",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("List of users are ", 1),
            mustache(
                MustacheKind::SafeMustache,
                "\n  users.map((user) => {\n    return user.username\n  }).join(', ')\n",
                (1, 21),
                (5, 3)
            ),
            raw(".", 5),
        ]
    );
}

#[test]
fn allow_safe_escaped_mustache() {
    let template = dedent(
        "List of users are @{{{
      users.map((user) => {
        return user.username
      }).join(', ')
    }}}.",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("List of users are ", 1),
            mustache(
                MustacheKind::EscapedSafeMustache,
                "\n  users.map((user) => {\n    return user.username\n  }).join(', ')\n",
                (1, 22),
                (5, 3)
            ),
            raw(".", 5),
        ]
    );
}

#[test]
fn parse_multiple_mustache_statements_in_a_single_line() {
    let template = dedent("Hello {{ username }}, your age is {{ age }}");

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            mustache(MustacheKind::Mustache, " username ", (1, 8), (1, 20)),
            raw(", your age is ", 1),
            mustache(MustacheKind::Mustache, " age ", (1, 36), (1, 43)),
        ]
    );
}

#[test]
fn parse_multiple_mustache_statements_in_multiple_lines() {
    let template = dedent(
        "
    Hello {{ username }}, your friends are {{
      users.map((user) => {
        return user.username
      }).join(', ')
    }}!
    Bye
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            mustache(MustacheKind::Mustache, " username ", (1, 8), (1, 20)),
            raw(", your friends are ", 1),
            mustache(
                MustacheKind::Mustache,
                "\n  users.map((user) => {\n    return user.username\n  }).join(', ')\n",
                (1, 41),
                (5, 2)
            ),
            raw("!", 5),
            newline(5),
            raw("Bye", 6),
        ]
    );
}

#[test]
fn raise_error_if_incomplete_mustache_statements() {
    let template = "Hello {{ username";

    let error = tokenize(template, &tags_def()).unwrap_err();

    assert_eq!(error.to_string(), "Missing token \"}\"");
    assert_eq!(error.line(), 1);
}

#[test]
fn parse_3_mustache_statements_in_a_single_line() {
    let template = dedent("{{ username }}, {{ age }} and {{ state }}");

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            mustache(MustacheKind::Mustache, " username ", (1, 2), (1, 14)),
            raw(", ", 1),
            mustache(MustacheKind::Mustache, " age ", (1, 18), (1, 25)),
            raw(" and ", 1),
            mustache(MustacheKind::Mustache, " state ", (1, 32), (1, 41)),
        ]
    );
}

#[test]
fn work_fine_with_escaped_and_regular_mustache_braces() {
    let template = dedent("{{ username }}, @{{ age }}");

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            mustache(MustacheKind::Mustache, " username ", (1, 2), (1, 14)),
            raw(", ", 1),
            mustache(MustacheKind::EscapedMustache, " age ", (1, 19), (1, 26)),
        ]
    );
}

#[test]
fn work_fine_with_multiline_escaped() {
    let template = dedent(
        "{{ username }}, @{{
      users.map((user) => user.username)
    }}",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            mustache(MustacheKind::Mustache, " username ", (1, 2), (1, 14)),
            raw(", ", 1),
            mustache(
                MustacheKind::EscapedMustache,
                "\n  users.map((user) => user.username)\n",
                (1, 19),
                (3, 2)
            ),
        ]
    );
}

#[test]
fn parse_multiple_mustache_statements_when_escaped_and_unescaped() {
    let template = dedent("Hello @{{ username }}, your age is {{ age }}");

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            mustache(MustacheKind::EscapedMustache, " username ", (1, 9), (1, 21)),
            raw(", your age is ", 1),
            mustache(MustacheKind::Mustache, " age ", (1, 37), (1, 44)),
        ]
    );
}

#[test]
fn raise_error_if_mustache_is_not_properly_closed() {
    let template = dedent("Hello {{ username }.");

    let error = tokenize(&template, &tags_def()).unwrap_err();

    assert_eq!(error.to_string(), "Missing token \"}\"");
    assert_eq!(error.line(), 1);
}

#[test]
fn raise_error_if_multiple_mustache_is_not_properly_closed() {
    let template = dedent(
        "Hello {{
      users.map((user) => {
        return user.username
      }) }
    }",
    );

    let error = tokenize(&template, &tags_def()).unwrap_err();

    assert_eq!(error.to_string(), "Missing token \"}\"");
    assert_eq!(error.line(), 5);
}
