//! Helpers shared by the integration tests: the `dedent` of the specs, a short way to tokenize
//! and constructors for the expected tokens, all with the file name `eval.edge`.

#![allow(dead_code)]

use crate::lexer::{
    CommentToken, LexerError, LexerLoc, MustacheKind, MustacheProps, MustacheToken, NewLineToken,
    Position, RawToken, TagKind, TagProps, TagToken, Tags, Token, Tokenizer, TokenizerOptions,
};

pub(crate) const FILENAME: &str = "eval.edge";

/// Ports the `dedent` npm package (1.x) used by the specs to write templates.
///
/// The indentation removed is the smallest one among the lines that start with whitespace and
/// have text, every line that starts with a space or a tab loses that many chars, and the
/// result is trimmed.
pub(crate) fn dedent(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();

    let min_indent = lines
        .iter()
        .filter_map(|line| {
            let indent = line.chars().take_while(|c| c.is_whitespace()).count();
            (indent > 0 && line.chars().nth(indent).is_some()).then_some(indent)
        })
        .min();

    let dedented = match min_indent {
        Some(indent) => lines
            .iter()
            .map(|line| {
                if line.starts_with(' ') || line.starts_with('\t') {
                    line.chars().skip(indent).collect()
                } else {
                    line.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        None => text.to_string(),
    };

    dedented.trim().to_string()
}

/// Tokenizes a template of `eval.edge`.
pub(crate) fn tokenize(template: &str, tags: &Tags) -> Result<Vec<Token>, LexerError> {
    Tokenizer::new(template, tags, TokenizerOptions::new(FILENAME)).tokenize()
}

pub(crate) fn raw(value: &str, line: usize) -> Token {
    Token::Raw(RawToken {
        value: value.to_string(),
        line,
        filename: FILENAME.to_string(),
    })
}

pub(crate) fn newline(line: usize) -> Token {
    Token::NewLine(NewLineToken {
        line,
        filename: FILENAME.to_string(),
    })
}

pub(crate) fn comment(value: &str, start: (usize, usize), end: (usize, usize)) -> Token {
    Token::Comment(CommentToken {
        value: value.to_string(),
        loc: loc(start, end),
        filename: FILENAME.to_string(),
    })
}

pub(crate) fn mustache(
    kind: MustacheKind,
    js_arg: &str,
    start: (usize, usize),
    end: (usize, usize),
) -> Token {
    Token::Mustache(MustacheToken {
        kind,
        properties: MustacheProps {
            js_arg: js_arg.to_string(),
        },
        loc: loc(start, end),
        filename: FILENAME.to_string(),
    })
}

pub(crate) fn tag(
    name: &str,
    js_arg: &str,
    start: (usize, usize),
    end: (usize, usize),
    children: Vec<Token>,
) -> Token {
    tag_token(TagKind::Tag, name, js_arg, false, (start, end), children)
}

pub(crate) fn escaped_tag(
    name: &str,
    js_arg: &str,
    start: (usize, usize),
    end: (usize, usize),
    children: Vec<Token>,
) -> Token {
    tag_token(
        TagKind::EscapedTag,
        name,
        js_arg,
        false,
        (start, end),
        children,
    )
}

pub(crate) fn selfclosed_tag(
    name: &str,
    js_arg: &str,
    start: (usize, usize),
    end: (usize, usize),
) -> Token {
    tag_token(TagKind::Tag, name, js_arg, true, (start, end), Vec::new())
}

fn tag_token(
    kind: TagKind,
    name: &str,
    js_arg: &str,
    selfclosed: bool,
    (start, end): ((usize, usize), (usize, usize)),
    children: Vec<Token>,
) -> Token {
    Token::Tag(TagToken {
        kind,
        properties: TagProps {
            name: name.to_string(),
            js_arg: js_arg.to_string(),
            selfclosed,
        },
        loc: loc(start, end),
        children,
        filename: FILENAME.to_string(),
    })
}

pub(crate) fn loc(start: (usize, usize), end: (usize, usize)) -> LexerLoc {
    LexerLoc {
        start: Position {
            line: start.0,
            col: start.1,
        },
        end: Position {
            line: end.0,
            col: end.1,
        },
    }
}
