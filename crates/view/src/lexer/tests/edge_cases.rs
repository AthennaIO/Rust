//! Cases that are not in the specs of edge-lexer: columns of non-ASCII text, line endings,
//! the fields of each error, and some behaviors of edge-lexer worth pinning down.

#![allow(clippy::unwrap_used)]

use super::common::{FILENAME, comment, escaped_tag, mustache, newline, raw, tag, tokenize};
use crate::lexer::{LexerError, MustacheKind, TagDefinition, Tags, Token};

fn tags_def() -> Tags {
    let block = TagDefinition {
        block: true,
        seekable: true,
        ..Default::default()
    };
    let inline = TagDefinition {
        seekable: true,
        ..Default::default()
    };

    Tags::from([
        ("if".to_string(), block),
        ("include".to_string(), inline),
        ("else".to_string(), TagDefinition::default()),
    ])
}

#[test]
fn count_mustache_columns_in_chars() {
    let tokens = tokenize("Née {{ name }} 😀 {{ years }}", &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Née ", 1),
            mustache(MustacheKind::Mustache, " name ", (1, 6), (1, 14)),
            raw(" 😀 ", 1),
            mustache(MustacheKind::Mustache, " years ", (1, 19), (1, 28)),
        ]
    );
}

#[test]
fn count_tag_columns_in_chars() {
    let tokens = tokenize("@if(résumé.naïve)\n  Née\n@endif", &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![tag(
            "if",
            "résumé.naïve",
            (1, 4),
            (1, 17),
            vec![newline(1), raw("  Née", 2)]
        )]
    );
}

#[test]
fn count_error_columns_in_chars() {
    let error = tokenize("@include('café') née", &tags_def()).unwrap_err();

    assert_eq!(
        error,
        LexerError::CannotSeekStatement {
            chars: " née".to_string(),
            line: 1,
            col: 16,
            filename: FILENAME.to_string(),
        }
    );
    assert_eq!(error.code(), "E_CANNOT_SEEK_STATEMENT");
}

#[test]
fn split_lines_on_crlf_and_lone_cr() {
    let tokens = tokenize("Hello\r\n{{ name }}\rBye", &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("Hello", 1),
            newline(1),
            mustache(MustacheKind::Mustache, " name ", (2, 2), (2, 10)),
            newline(2),
            raw("Bye", 3),
        ]
    );
}

#[test]
fn keep_empty_lines_as_empty_raw_text() {
    assert_eq!(tokenize("", &tags_def()).unwrap(), vec![raw("", 1)]);
    assert_eq!(
        tokenize("\n", &tags_def()).unwrap(),
        vec![raw("", 1), newline(1), raw("", 2)]
    );
}

#[test]
fn keep_a_tilde_after_a_mustache_as_raw_text() {
    let tokens = tokenize("{{ a }}~\nb", &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            mustache(MustacheKind::Mustache, " a ", (1, 2), (1, 7)),
            raw("~", 1),
            newline(1),
            raw("b", 2),
        ]
    );
}

#[test]
fn keep_unknown_tags_and_their_arguments_as_raw_text() {
    let tokens = tokenize("@foo(\n  1\n)\n@endif", &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![
            raw("@foo(", 1),
            newline(1),
            raw("  1", 2),
            newline(2),
            raw(")", 3),
            newline(3),
            raw("@endif", 4),
        ]
    );
}

#[test]
fn ignore_the_rest_of_the_line_after_a_tag_without_arguments() {
    let tokens = tokenize("@else Hello {{ name }}", &tags_def()).unwrap();

    assert_eq!(tokens, vec![tag("else", "", (1, 6), (1, 6), vec![])]);
}

#[test]
fn open_a_block_with_an_escaped_block_tag() {
    let tokens = tokenize("@@if(x)\nhi\n@endif", &tags_def()).unwrap();

    assert_eq!(
        tokens,
        vec![escaped_tag(
            "if",
            "x",
            (1, 5),
            (1, 7),
            vec![newline(1), raw("hi", 2)]
        )]
    );

    let error = tokenize("@@if(x)\nhi", &tags_def()).unwrap_err();
    assert_eq!(error.to_string(), "Unclosed tag if");
}

#[test]
fn drop_the_line_break_only_when_the_closing_tag_ends_with_a_tilde() {
    let dropped = tokenize("@if(x)\n@end~\nworld", &tags_def()).unwrap();
    let kept = tokenize("@if(x)\n@end~ \nworld", &tags_def()).unwrap();

    let if_tag = tag("if", "x", (1, 4), (1, 6), vec![]);
    assert_eq!(dropped, vec![if_tag.clone(), raw("world", 3)]);
    assert_eq!(kept, vec![if_tag, newline(2), raw("world", 3)]);
}

#[test]
fn keep_the_at_sign_before_a_comment_as_raw_text() {
    let tokens = tokenize("@{{-- c --}}", &tags_def()).unwrap();

    assert_eq!(tokens, vec![raw("@", 1), comment(" c ", (1, 5), (1, 12))]);
}

#[test]
fn report_the_fields_of_each_error() {
    let cases = [
        (
            "@if(x)\n  hi",
            "E_UNCLOSED_TAG",
            LexerError::UnclosedTag {
                tag: "if".to_string(),
                line: 1,
                col: 4,
                filename: FILENAME.to_string(),
            },
        ),
        (
            "@if((2 + 2)\n@endif",
            "E_UNCLOSED_PAREN",
            LexerError::UnclosedParen {
                line: 1,
                col: 4,
                filename: FILENAME.to_string(),
            },
        ),
        (
            "@if username",
            "E_UNOPENED_PAREN",
            LexerError::UnopenedParen {
                line: 1,
                col: 4,
                filename: FILENAME.to_string(),
            },
        ),
        (
            "Hello {{ username",
            "E_UNCLOSED_CURLY_BRACE",
            LexerError::UnclosedCurlyBrace {
                line: 1,
                col: 8,
                filename: FILENAME.to_string(),
            },
        ),
        (
            "{{\n a\n",
            "E_UNCLOSED_CURLY_BRACE",
            LexerError::UnclosedCurlyBrace {
                line: 3,
                col: 0,
                filename: FILENAME.to_string(),
            },
        ),
    ];

    for (template, code, expected) in cases {
        let error = tokenize(template, &tags_def()).unwrap_err();

        assert_eq!(error, expected, "{template:?}");
        assert_eq!(error.code(), code, "{template:?}");
    }
}

#[test]
fn read_many_mustache_statements_of_one_line() {
    let template = "{{ a }}".repeat(50_000);

    let tokens = tokenize(&template, &tags_def()).unwrap();

    assert_eq!(tokens.len(), 50_000);
    assert_eq!(
        tokens.last(),
        Some(&mustache(
            MustacheKind::Mustache,
            " a ",
            (1, 349_995),
            (1, 350_000)
        ))
    );
    assert!(tokens.iter().all(Token::is_mustache));
}

#[test]
fn refuses_blocks_nested_too_deeply() {
    let mut tags = crate::lexer::Tags::new();
    tags.insert(
        "if".into(),
        crate::lexer::TagDefinition {
            block: true,
            seekable: true,
            ..Default::default()
        },
    );

    let template = "@if(x)\n".repeat(100_000);
    let options = crate::lexer::TokenizerOptions::new("deep.edge");
    let error = crate::lexer::Tokenizer::new(&template, &tags, options).tokenize();

    assert!(matches!(
        error,
        Err(crate::lexer::LexerError::NestedTooDeeply { line: 65, .. })
    ));

    let template = format!("{}{}", "@if(x)\n".repeat(64), "@end\n".repeat(64));
    let options = crate::lexer::TokenizerOptions::new("deep.edge");

    assert!(
        crate::lexer::Tokenizer::new(&template, &tags, options)
            .tokenize()
            .is_ok()
    );
}
