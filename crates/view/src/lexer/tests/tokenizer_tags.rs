//! Ported from `tests/tokenizer_tags.spec.ts` of edge-lexer 6.0.5.

#![allow(clippy::unwrap_used)]

use super::common::{dedent, escaped_tag, mustache, newline, raw, selfclosed_tag, tag, tokenize};
use crate::lexer::{MustacheKind, TagDefinition, Tags, Tokenizer, TokenizerOptions};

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
        (
            "each".to_string(),
            TagDefinition {
                block: true,
                seekable: true,
                ..Default::default()
            },
        ),
    ])
}

#[test]
fn tokenize_a_template_into_tokens() {
    let template = dedent(
        "
    Hello

    @if(username)
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag("if", "username", (3, 4), (3, 13), vec![]),
        ]
    );
}

#[test]
fn add_content_inside_tags_as_the_tag_children() {
    let template = dedent(
        "
    Hello

    @if(username)
      Hello
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag(
                "if",
                "username",
                (3, 4),
                (3, 13),
                vec![newline(3), raw("  Hello", 4)]
            ),
        ]
    );
}

#[test]
fn allow_nested_tags() {
    let template = dedent(
        "
    Hello

    @if(username)
      @if(username === 'lima')
        Hi
      @endif
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag(
                "if",
                "username",
                (3, 4),
                (3, 13),
                vec![
                    newline(3),
                    tag(
                        "if",
                        "username === 'lima'",
                        (4, 6),
                        (4, 26),
                        vec![newline(4), raw("    Hi", 5)]
                    ),
                ]
            ),
        ]
    );
}

#[test]
fn parse_when_statement_is_in_multiple_lines() {
    let template = dedent(
        "
    Hello

    @if(
      username
    )
      Hello
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag(
                "if",
                "\n  username\n",
                (3, 4),
                (5, 1),
                vec![newline(5), raw("  Hello", 6)]
            ),
        ]
    );
}

#[test]
fn parse_when_statement_is_in_multiple_lines_and_has_internal_parens_too() {
    let template = dedent(
        "
    Hello

    @if((
      2 + 2) * 3 === 12
    )
      Answer is 12
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag(
                "if",
                "(\n  2 + 2) * 3 === 12\n",
                (3, 4),
                (5, 1),
                vec![newline(5), raw("  Answer is 12", 6)]
            ),
        ]
    );
}

#[test]
fn parse_inline_tags() {
    let template = dedent("@include('partials.user')");

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![tag("include", "'partials.user'", (1, 9), (1, 25), vec![])]
    );
}

#[test]
fn parse_inline_tags_which_are_not_seekable() {
    let template = dedent(
        "
    @if(username)
      Hello
    @else
      Hello guest
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![tag(
            "if",
            "username",
            (1, 4),
            (1, 13),
            vec![
                newline(1),
                raw("  Hello", 2),
                tag("else", "", (3, 5), (3, 5), vec![]),
                newline(3),
                raw("  Hello guest", 4),
            ]
        )]
    );
}

#[test]
fn ignore_tag_when_not_registered() {
    let template = dedent(
        "
    @foo('hello world')
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(tokens, vec![raw("@foo('hello world')", 1)]);
}

#[test]
fn ignore_tag_when_escaped() {
    let template = dedent(
        "@@if(username)
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![escaped_tag("if", "username", (1, 5), (1, 14), vec![])]
    );
}

#[test]
fn throw_exception_when_tag_is_still_seeking() {
    let template = dedent(
        "@if((2 + 2)
    @endif",
    );

    let error = tokenize(&template, &tags_def()).unwrap_err();

    assert_eq!(error.to_string(), "Missing token \")\"");
    assert_eq!(error.line(), 1);
}

#[test]
fn throw_exception_when_there_is_inline_content_in_the_tag_opening_statement() {
    let template = dedent("@include('foo') hello world");

    let error = tokenize(&template, &tags_def()).unwrap_err();

    assert_eq!(error.to_string(), "Unexpected token \" hello world\"");
    assert_eq!(error.line(), 1);
    assert_eq!(error.col(), 15);
}

#[test]
fn throw_exception_when_opening_brace_is_in_a_different_line() {
    let template = dedent(
        "
    @if
    (
      username
    )
    @endif
    ",
    );

    let error = tokenize(&template, &tags_def()).unwrap_err();

    assert_eq!(error.to_string(), "Missing token \"(\"");
    assert_eq!(error.line(), 1);
    assert_eq!(error.col(), 3);
}

#[test]
fn do_not_raise_exception_when_tag_is_not_seekable_and_has_no_parens() {
    let template = dedent(
        "
    @else
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(tokens, vec![tag("else", "", (1, 5), (1, 5), vec![])]);
}

#[test]
fn consume_one_liner_inline_tag() {
    let template = "@include('header')";

    let tokens = tokenize(template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![tag("include", "'header'", (1, 9), (1, 18), vec![])]
    );
}

#[test]
fn throw_exception_when_there_are_unclosed_tags() {
    let template = dedent(
        "
      @if(username)
        Hello world
    ",
    );

    let error = tokenize(&template, &tags_def()).unwrap_err();

    assert_eq!(error.to_string(), "Unclosed tag if");
}

#[test]
fn throw_exception_when_there_are_unclosed_nested_tags() {
    let template = dedent(
        "
      @if(username)
        @each(user in users)
      @endif
    ",
    );

    let error = tokenize(&template, &tags_def()).unwrap_err();

    assert_eq!(error.to_string(), "Unclosed tag each");
}

#[test]
fn work_fine_if_a_tag_is_self_closed() {
    let template = dedent(
        "
    @!each(user in users, include = 'user')
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![selfclosed_tag(
            "each",
            "user in users, include = 'user'",
            (1, 7),
            (1, 39)
        )]
    );
}

#[test]
fn work_fine_when_bang_is_defined_in_tag_jsarg() {
    let template = dedent(
        "
    @if(!user)
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(tokens, vec![tag("if", "!user", (1, 4), (1, 10), vec![])]);
}

#[test]
fn remove_newline_after_the_tag() {
    let template = dedent(
        "
    Hello

    @if(username)~
      Hello
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag("if", "username", (3, 4), (3, 13), vec![raw("  Hello", 4)]),
        ]
    );
}

#[test]
fn remove_newline_after_the_tag_spanned_over_multiple_lines() {
    let template = dedent(
        "
    Hello

    @if(
      username
    )~
      Hello
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag(
                "if",
                "\n  username\n",
                (3, 4),
                (5, 1),
                vec![raw("  Hello", 6)]
            ),
        ]
    );
}

#[test]
fn remove_newline_between_two_tags() {
    let template = dedent(
        "
    Hello

    @if(username)~
      @if(age)
      Hello
      @endif
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag(
                "if",
                "username",
                (3, 4),
                (3, 13),
                vec![tag(
                    "if",
                    "age",
                    (4, 6),
                    (4, 10),
                    vec![newline(4), raw("  Hello", 5)]
                )]
            ),
        ]
    );
}

#[test]
fn remove_newline_between_two_tags_when_spanned_over_multiple_lines() {
    let template = dedent(
        "
    Hello

    @if(
      username
    )~
      @if(age)
      Hello
      @endif
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag(
                "if",
                "\n  username\n",
                (3, 4),
                (5, 1),
                vec![tag(
                    "if",
                    "age",
                    (6, 6),
                    (6, 10),
                    vec![newline(6), raw("  Hello", 7)]
                )]
            ),
        ]
    );
}

#[test]
fn remove_newline_after_the_tag_when_tag_has_nonewline_property() {
    let template = dedent(
        "
    Hello

    @if(username)
      Hello
    @endif
    ",
    );
    let tags = Tags::from([(
        "if".to_string(),
        TagDefinition {
            block: true,
            seekable: true,
            no_new_line: true,
        },
    )]);

    let tokens = tokenize(&template, &tags).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag("if", "username", (3, 4), (3, 13), vec![raw("  Hello", 4)]),
        ]
    );
}

#[test]
fn remove_newline_between_two_tags_when_tag_has_nonewline_property() {
    let template = dedent(
        "
    Hello

    @if(
      username
    )
      @if(age)
      Hello
      @endif
    @endif
    ",
    );
    let tags = Tags::from([(
        "if".to_string(),
        TagDefinition {
            block: true,
            seekable: true,
            no_new_line: true,
        },
    )]);

    let tokens = tokenize(&template, &tags).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag(
                "if",
                "\n  username\n",
                (3, 4),
                (5, 1),
                vec![tag("if", "age", (6, 6), (6, 10), vec![raw("  Hello", 7)])]
            ),
        ]
    );
}

#[test]
fn remove_newline_after_the_endblock() {
    let template = dedent(
        "
    @if(username)~
      Hello
    @endif~
    world
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            tag("if", "username", (1, 4), (1, 13), vec![raw("  Hello", 2)]),
            raw("world", 4),
        ]
    );
}

#[test]
fn remove_newline_with_non_seekable_tag() {
    let template = dedent(
        "
    Hello
    @include~
    Hi
    ",
    );
    let tags = Tags::from([(
        "include".to_string(),
        TagDefinition {
            block: false,
            seekable: false,
            ..Default::default()
        },
    )]);

    let tokens = tokenize(&template, &tags).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            tag("include", "", (2, 8), (2, 8), vec![]),
            raw("Hi", 3),
        ]
    );
}

#[test]
fn transform_lines_using_on_line_method() {
    let template = dedent(
        "
    @ui.form()
      Hello
    @end
    world
    ",
    );
    let tags = Tags::from([(
        "component".to_string(),
        TagDefinition {
            block: true,
            seekable: true,
            ..Default::default()
        },
    )]);
    let options = TokenizerOptions::new("eval.edge").with_on_line(|line| {
        if line.trim() == "@ui.form()" {
            "@component('ui.form')".to_string()
        } else {
            line.to_string()
        }
    });

    let tokens = Tokenizer::new(&template, &tags, options)
        .tokenize()
        .unwrap();

    assert_eq!(
        tokens,
        vec![
            tag(
                "component",
                "'ui.form'",
                (1, 11),
                (1, 21),
                vec![newline(1), raw("  Hello", 2)]
            ),
            newline(3),
            raw("world", 4),
        ]
    );
}

#[test]
fn allow_claiming_tags() {
    let template = dedent(
        "
    Hello

    @hl.modal(username)
    @end
    ",
    );
    let options = TokenizerOptions::new("eval.edge").with_claim_tag(|name| {
        let definition = TagDefinition {
            block: true,
            seekable: true,
            ..Default::default()
        };
        (name == "hl.modal").then_some(definition)
    });

    let tokens = Tokenizer::new(&template, &Tags::new(), options)
        .tokenize()
        .unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag("hl.modal", "username", (3, 10), (3, 19), vec![]),
        ]
    );
}

#[test]
fn track_whitespaces_before_the_opening_parenthesis() {
    let template = dedent(
        "
    Hello

    @if  (username)
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag("if", "username", (3, 6), (3, 15), vec![]),
        ]
    );
}

#[test]
fn do_not_track_whitespaces_before_the_closing_parenthesis() {
    let template = dedent(
        "
    Hello

    @if(username  )
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag("if", "username  ", (3, 4), (3, 15), vec![]),
        ]
    );
}

#[test]
fn track_whitespaces_before_the_starting_of_tag() {
    let template = dedent(
        "
    Hello

      @if(username)
      @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag("if", "username", (3, 6), (3, 15), vec![]),
        ]
    );
}

#[test]
fn track_columns_for_multiline_expression() {
    let template = dedent(
        "
    Hello

    @if(
      username && age
    )
    @endif
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            raw("", 2),
            tag("if", "\n  username && age\n", (3, 4), (5, 1), vec![]),
        ]
    );
}

#[test]
fn track_columns_for_mustache_statement() {
    let template = dedent(
        "
    Hello {{ username }}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            mustache(MustacheKind::Mustache, " username ", (1, 8), (1, 20)),
        ]
    );
}

#[test]
fn track_columns_for_multiple_mustache_statements() {
    let template = dedent(
        "
    Hello {{ username }}, your age is {{ age }}
    ",
    );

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
fn track_columns_for_multiline_mustache_statements() {
    let template = dedent(
        "
    Hello {{
      username
    }}, your age is {{ age }}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            mustache(MustacheKind::Mustache, "\n  username\n", (1, 8), (3, 2)),
            raw(", your age is ", 3),
            mustache(MustacheKind::Mustache, " age ", (3, 18), (3, 25)),
        ]
    );
}

#[test]
fn track_columns_for_multiline_safe_mustache_statements() {
    let template = dedent(
        "
    Hello {{{
      username
    }}}, your age is {{ age }}
    ",
    );

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello ", 1),
            mustache(MustacheKind::SafeMustache, "\n  username\n", (1, 9), (3, 3)),
            raw(", your age is ", 3),
            mustache(MustacheKind::Mustache, " age ", (3, 19), (3, 26)),
        ]
    );
}
