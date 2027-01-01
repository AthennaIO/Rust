//! Reads a Rust file into what the rules look at: its syntax, its comments and its lines.

use std::ops::Range;
use std::str::FromStr;

use proc_macro2::{TokenStream, TokenTree};
use syn::spanned::Spanned;

/// A file of the project, ready for the rules.
pub(crate) struct Source {
    /// The path from the root of the project, with `/`.
    pub(crate) path: String,
    pub(crate) syntax: syn::File,
    /// The comments that are not documentation, with the ones of consecutive lines joined.
    pub(crate) comments: Vec<Comment>,
    /// The `///` and `//!` texts, one for each item.
    pub(crate) docs: Vec<Comment>,
    /// Whether each line has code, which leaves out the comments and the blank lines.
    code: Vec<bool>,
    /// The lines of the modules with `#[cfg(test)]`.
    tests: Vec<Range<usize>>,
}

/// A comment, without its slashes.
#[derive(Debug, Clone)]
pub(crate) struct Comment {
    /// The first line, counted from 1.
    pub(crate) line: usize,
    pub(crate) end: usize,
    pub(crate) lines: Vec<String>,
    /// Whether there is code before it, in the same line.
    pub(crate) after_code: bool,
}

impl Source {
    /// Read the text of a file. Fails when it is not valid Rust.
    pub(crate) fn parse(path: impl Into<String>, text: &str) -> syn::Result<Self> {
        let tokens = TokenStream::from_str(text)?;
        let syntax = syn::parse2(tokens.clone())?;
        let mut scan = Scan::new(text);

        scan.tokens(tokens);
        scan.gap(text.len());

        Ok(Self {
            path: path.into(),
            tests: test_modules(&syntax),
            syntax,
            comments: join(scan.comments),
            docs: join(scan.docs),
            code: scan.code,
        })
    }

    /// Whether the whole file is for tests.
    pub(crate) fn is_test(&self) -> bool {
        self.path.split('/').any(|part| part == "tests") || self.path.ends_with("/tests.rs")
    }

    /// Whether the line is part of a test.
    pub(crate) fn in_test(&self, line: usize) -> bool {
        self.is_test() || self.tests.iter().any(|range| range.contains(&line))
    }

    /// How many lines of the range have code.
    pub(crate) fn code_lines(&self, range: Range<usize>) -> usize {
        range.filter(|line| self.has_code(*line)).count()
    }

    /// The first line with code, from this one.
    pub(crate) fn first_code(&self, line: usize) -> usize {
        (line..=self.code.len())
            .find(|line| self.has_code(*line))
            .unwrap_or(line)
    }

    /// How many lines of the file have code, without its tests.
    pub(crate) fn size(&self) -> usize {
        (1..=self.code.len())
            .filter(|line| self.has_code(*line) && !self.in_test(*line))
            .count()
    }

    /// Whether there is a comment in the line, or just above it.
    pub(crate) fn has_comment_at(&self, line: usize) -> bool {
        self.comments
            .iter()
            .any(|comment| comment.line <= line && comment.end + 1 >= line)
    }

    fn has_code(&self, line: usize) -> bool {
        self.code
            .get(line.wrapping_sub(1))
            .copied()
            .unwrap_or(false)
    }
}

/// The lines of the modules with `#[cfg(test)]`.
fn test_modules(syntax: &syn::File) -> Vec<Range<usize>> {
    syntax
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Mod(module) if module.attrs.iter().any(is_cfg_test) => {
                let span = module.span();

                Some(span.start().line..span.end().line + 1)
            }
            _ => None,
        })
        .collect()
}

fn is_cfg_test(attribute: &syn::Attribute) -> bool {
    attribute.path().is_ident("cfg")
        && attribute
            .parse_args::<syn::Ident>()
            .is_ok_and(|name| name == "test")
}

/// Join the comments of consecutive lines: for who reads, they are one.
fn join(comments: Vec<Comment>) -> Vec<Comment> {
    let mut joined: Vec<Comment> = Vec::new();

    for comment in comments {
        match joined.last_mut() {
            Some(last)
                if last.end + 1 == comment.line && !last.after_code && !comment.after_code =>
            {
                last.end = comment.end;
                last.lines.extend(comment.lines);
            }
            _ => joined.push(comment),
        }
    }

    joined
}

/// Walks the tokens in order. The parser gives no comment, but they are all in the space
/// between two tokens, where a `//` cannot be part of a text.
struct Scan<'a> {
    text: &'a str,
    /// Where each line starts.
    starts: Vec<usize>,
    /// Where the last token ended.
    position: usize,
    comments: Vec<Comment>,
    docs: Vec<Comment>,
    code: Vec<bool>,
}

impl<'a> Scan<'a> {
    fn new(text: &'a str) -> Self {
        let mut starts = vec![0];

        starts.extend(text.match_indices('\n').map(|(index, _)| index + 1));

        Self {
            text,
            code: vec![false; starts.len()],
            starts,
            position: 0,
            comments: Vec::new(),
            docs: Vec::new(),
        }
    }

    fn tokens(&mut self, tokens: TokenStream) {
        for token in tokens {
            match token {
                TokenTree::Group(group) => {
                    self.token(group.span_open().byte_range());
                    self.tokens(group.stream());
                    self.token(group.span_close().byte_range());
                }
                token => self.token(token.span().byte_range()),
            }
        }
    }

    fn token(&mut self, range: Range<usize>) {
        // A `///` is five tokens with the same place, and a group without delimiters has none.
        if range.start < self.position || range.is_empty() {
            return;
        }

        self.gap(range.start);

        let text = &self.text[range.clone()];

        if text.starts_with("//") || text.starts_with("/*") {
            let doc = self.comment(range.start, text);

            self.docs.push(doc);
        } else {
            for line in self.line(range.start)..=self.line(range.end - 1) {
                self.code[line - 1] = true;
            }
        }

        self.position = range.end;
    }

    /// Read the comments up to the next token.
    fn gap(&mut self, end: usize) {
        while let Some(found) = self.text[self.position..end].find('/') {
            let start = self.position + found;
            let rest = &self.text[start..end];
            let length = if rest.starts_with("/*") {
                block_length(rest)
            } else {
                rest.find('\n').unwrap_or(rest.len())
            };
            let comment = self.comment(start, &rest[..length]);

            self.comments.push(comment);
            self.position = start + length;
        }

        self.position = end;
    }

    fn comment(&self, start: usize, text: &str) -> Comment {
        let line = self.line(start);
        let lines: Vec<String> = text.lines().map(clean).collect();

        Comment {
            line,
            end: line + lines.len().saturating_sub(1),
            lines,
            after_code: self.code[line - 1],
        }
    }

    fn line(&self, position: usize) -> usize {
        self.starts.partition_point(|start| *start <= position)
    }
}

/// The length of a `/* */`, which may have others inside.
fn block_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let (mut depth, mut index) = (0, 0);

    while index + 1 < bytes.len() {
        match &bytes[index..index + 2] {
            b"/*" => depth += 1,
            b"*/" => depth -= 1,
            _ => {
                index += 1;
                continue;
            }
        }

        index += 2;

        if depth == 0 {
            return index;
        }
    }

    text.len()
}

/// A line of a comment without what marks it as one.
fn clean(line: &str) -> String {
    let line = line.trim();
    let line = line.strip_suffix("*/").unwrap_or(line);

    for mark in ["///", "//!", "//", "/**", "/*!", "/*", "*"] {
        if let Some(rest) = line.strip_prefix(mark) {
            return rest.trim().to_string();
        }
    }

    line.to_string()
}
