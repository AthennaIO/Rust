//! Converts the text of a template into tokens.

use super::detector::{RuntimeMustache, RuntimeTag, get_mustache, get_tag};
use super::error::LexerError;
use super::options::{Tags, TokenizerOptions};
use super::scanner::Scanner;
use super::text::{head, is_blank, split_lines, tail, trim};
use super::token::{
    CommentToken, LexerLoc, MustacheKind, MustacheProps, MustacheToken, NewLineToken, Position,
    RawToken, TagKind, TagProps, TagToken, Token,
};

/// A tag whose arguments are still being read, until the closing `)`.
#[derive(Debug)]
struct TagStatement {
    tag: RuntimeTag,
    scanner: Scanner,
}

/// A mustache statement or comment still being read, until its closing braces.
#[derive(Debug)]
struct MustacheStatement {
    mustache: RuntimeMustache,
    scanner: Scanner,
}

/// How many blocks may open inside one another.
pub(crate) const MAX_NESTING: usize = 64;

/// Converts the text of an Edge template into a list of [`Token`]s.
///
/// The template is read line by line. A line that starts with a known `@tag` is a tag, the
/// `{{ }}`, `{{{ }}}` and `{{-- --}}` statements of the other lines are mustaches and comments,
/// and the rest is raw text. The tokens of a block tag go in its `children` until `@end` or
/// `@end<name>`.
#[derive(Debug)]
pub(crate) struct Tokenizer<'a> {
    template: &'a str,
    tags: &'a Tags,
    options: TokenizerOptions<'a>,
    /// The line being read, starting at 1.
    line: usize,
    /// Whether the last line that was not a continuation or a closing tag was a tag. Two tags
    /// in a row get a line break between them.
    is_last_line_a_tag: bool,
    /// Drops the next line break, after a `~` or a tag with `no_new_line`.
    drop_new_line: bool,
    /// The block tags opened and not closed yet, the most recent last.
    opened_tags: Vec<TagToken>,
    tokens: Vec<Token>,
    tag_statement: Option<TagStatement>,
    mustache_statement: Option<MustacheStatement>,
}

impl<'a> Tokenizer<'a> {
    /// Creates a tokenizer for a template, with the known tags and the options.
    pub(crate) fn new(template: &'a str, tags: &'a Tags, options: TokenizerOptions<'a>) -> Self {
        Self {
            template,
            tags,
            options,
            line: 0,
            is_last_line_a_tag: false,
            drop_new_line: false,
            opened_tags: Vec::new(),
            tokens: Vec::new(),
            tag_statement: None,
            mustache_statement: None,
        }
    }

    /// Reads the whole template and returns its tokens.
    ///
    /// # Errors
    ///
    /// Returns a [`LexerError`] when:
    ///
    /// - a tag has content after its closing `)` ([`LexerError::CannotSeekStatement`]);
    /// - the template ends before the `)` of a tag ([`LexerError::UnclosedParen`]);
    /// - a tag that takes arguments has no `(` after its name ([`LexerError::UnopenedParen`]);
    /// - the template ends before the closing braces of a mustache or comment
    ///   ([`LexerError::UnclosedCurlyBrace`]);
    /// - the template ends before a block tag is closed ([`LexerError::UnclosedTag`]).
    pub(crate) fn tokenize(mut self) -> Result<Vec<Token>, LexerError> {
        for line in split_lines(self.template) {
            self.line += 1;
            self.process_line(line)?;
        }

        self.check_for_errors()?;
        Ok(self.tokens)
    }

    /// Reads one line, depending on what is open and on what the line starts with.
    fn process_line(&mut self, line: &str) -> Result<(), LexerError> {
        let line = self.options.transform_line(line);

        if self.tag_statement.is_some() {
            self.feed_chars_to_current_tag(&['\n'])?;
            return self.feed_chars_to_current_tag(&line);
        }

        if self.mustache_statement.is_some() {
            self.feed_chars_to_current_mustache(&['\n']);
            self.feed_chars_to_current_mustache(&line);
            return Ok(());
        }

        if self.is_closing_tag(&line) {
            if let Some(tag) = self.opened_tags.pop() {
                self.consume_node(Token::Tag(tag));
            }

            if line.last() == Some(&'~') {
                self.drop_new_line = true;
            }
            return Ok(());
        }

        let tag = get_tag(&line, self.line, 0, self.tags, self.options.claim_tag());
        if let Some(tag) = tag {
            if self.is_last_line_a_tag {
                self.push_new_line();
            }

            self.is_last_line_a_tag = true;
            return self.handle_tag_opening(&line, tag);
        }

        self.is_last_line_a_tag = false;

        if let Some(mustache) = get_mustache(&line, self.line, 0) {
            self.push_new_line();
            self.handle_mustache_opening(&line, mustache);
            return Ok(());
        }

        self.push_new_line();
        self.consume_node(self.raw_node(&line));
        Ok(())
    }

    /// Starts a tag: consumes it right away when it takes no arguments, or starts reading its
    /// arguments after the `(`.
    fn handle_tag_opening(&mut self, line: &[char], mut tag: RuntimeTag) -> Result<(), LexerError> {
        if tag.seekable && !tag.has_brace {
            return Err(LexerError::UnopenedParen {
                line: tag.line,
                col: tag.col,
                filename: self.filename(),
            });
        }

        // A tag without arguments ignores the rest of its line, except a final `~`.
        if !tag.seekable {
            let drop_new_line = tag.no_new_line || line.last() == Some(&'~');
            let end = Position {
                line: tag.line,
                col: tag.col,
            };

            self.consume_tag(tag, String::new(), end)?;
            if drop_new_line {
                self.drop_new_line = true;
            }
            return Ok(());
        }

        tag.col += 1;

        let scanner = Scanner::new(")", ('(', ')'), self.line, tag.col);
        let arguments = tail(line, tag.col);
        self.tag_statement = Some(TagStatement { tag, scanner });

        self.feed_chars_to_current_tag(arguments)
    }

    /// Feeds chars to the open tag and consumes the tag once its `)` is found.
    fn feed_chars_to_current_tag(&mut self, content: &[char]) -> Result<(), LexerError> {
        let Some(mut statement) = self.tag_statement.take() else {
            return Ok(());
        };

        statement.scanner.scan(content);
        if !statement.scanner.closed {
            self.tag_statement = Some(statement);
            return Ok(());
        }

        let left_over = statement.scanner.left_over(content);
        let TagStatement { tag, scanner } = statement;
        let no_new_line = tag.no_new_line;
        self.consume_tag(tag, scanner.matched, scanner.loc)?;

        if trim(left_over) == ['~'] {
            self.drop_new_line = true;
            return Ok(());
        }

        if !is_blank(left_over) {
            return Err(LexerError::CannotSeekStatement {
                chars: left_over.iter().collect(),
                line: scanner.loc.line,
                col: scanner.loc.col,
                filename: self.filename(),
            });
        }

        if no_new_line {
            self.drop_new_line = true;
        }
        Ok(())
    }

    /// Starts the mustache statement found in the line, then every other one that follows it
    /// in the same line.
    fn handle_mustache_opening(&mut self, line: &[char], mustache: RuntimeMustache) {
        let mut next = self.start_mustache(line, mustache);

        while let Some((left_over, mustache)) = next {
            next = self.start_mustache(left_over, mustache);
        }
    }

    /// Feeds chars to the open mustache statement, then starts every other one that follows it
    /// in the same line.
    fn feed_chars_to_current_mustache(&mut self, content: &[char]) {
        if let Some((left_over, mustache)) = self.scan_mustache(content) {
            self.handle_mustache_opening(left_over, mustache);
        }
    }

    /// Consumes the text before the mustache as raw text and starts reading the mustache.
    ///
    /// Returns the rest of the line and the next mustache in it, when the mustache closes in
    /// the same line and is followed by another one.
    fn start_mustache<'l>(
        &mut self,
        line: &'l [char],
        mut mustache: RuntimeMustache,
    ) -> Option<(&'l [char], RuntimeMustache)> {
        let pattern = if mustache.is_comment {
            "--}}"
        } else if mustache.safe {
            "}}}"
        } else {
            "}}"
        };

        // The `@` of an escaped mustache is not raw text. The one before a comment is.
        let text_left_index = if mustache.escaped {
            mustache.real_col.saturating_sub(1)
        } else {
            mustache.real_col
        };

        if text_left_index > 0 {
            self.consume_node(self.raw_node(head(line, text_left_index)));
        }

        // The opening braces are as long as the closing ones.
        let braces = pattern.chars().count();
        mustache.col += braces;
        mustache.real_col += braces;

        let scanner = Scanner::new(pattern, ('{', '}'), mustache.line, mustache.col);
        self.mustache_statement = Some(MustacheStatement { mustache, scanner });

        self.scan_mustache(tail(line, mustache.real_col))
    }

    /// Scans chars of the open mustache statement and consumes it once its braces close.
    ///
    /// The text after the closing braces becomes raw text, unless it has another mustache,
    /// which is returned with that text to be started. Blank text is dropped.
    fn scan_mustache<'c>(&mut self, content: &'c [char]) -> Option<(&'c [char], RuntimeMustache)> {
        let mut statement = self.mustache_statement.take()?;

        statement.scanner.scan(content);
        if !statement.scanner.closed {
            self.mustache_statement = Some(statement);
            return None;
        }

        let left_over = statement.scanner.left_over(content);
        let MustacheStatement { mustache, scanner } = statement;
        let loc = LexerLoc {
            start: Position {
                line: mustache.line,
                col: mustache.col,
            },
            end: scanner.loc,
        };

        let node = if mustache.is_comment {
            Token::Comment(CommentToken {
                value: scanner.matched,
                loc,
                filename: self.filename(),
            })
        } else {
            Token::Mustache(MustacheToken {
                kind: mustache_kind(&mustache),
                properties: MustacheProps {
                    js_arg: scanner.matched,
                },
                loc,
                filename: self.filename(),
            })
        };
        self.consume_node(node);

        if is_blank(left_over) {
            return None;
        }

        if let Some(next) = get_mustache(left_over, scanner.loc.line, scanner.loc.col) {
            return Some((left_over, next));
        }

        self.consume_node(self.raw_node(left_over));
        None
    }

    /// Returns true when the line closes the most recent open tag, with `@end<name>` or
    /// `@end`, optionally followed by `~`.
    fn is_closing_tag(&self, line: &[char]) -> bool {
        let Some(recent_tag) = self.opened_tags.last() else {
            return false;
        };

        let line: String = trim(line).iter().collect();
        let end_statement = format!("@end{}", recent_tag.properties.name);

        line == end_statement
            || line.strip_suffix('~') == Some(end_statement.as_str())
            || line == "@end"
            || line == "@end~"
    }

    /// Opens a block tag, or consumes any other tag.
    ///
    /// Blocks open inside one another at most [`MAX_NESTING`] times: the tokens of a deeper
    /// template would take too much of the stack to use and to drop.
    fn consume_tag(
        &mut self,
        tag: RuntimeTag,
        js_arg: String,
        end: Position,
    ) -> Result<(), LexerError> {
        let opens_block = tag.block && !tag.selfclosed;

        if opens_block && self.opened_tags.len() >= MAX_NESTING {
            return Err(LexerError::NestedTooDeeply {
                tag: tag.name,
                line: tag.line,
                col: tag.col,
                filename: self.filename(),
            });
        }

        let token = TagToken {
            kind: if tag.escaped {
                TagKind::EscapedTag
            } else {
                TagKind::Tag
            },
            properties: TagProps {
                name: tag.name,
                js_arg,
                selfclosed: tag.selfclosed,
            },
            loc: LexerLoc {
                start: Position {
                    line: tag.line,
                    col: tag.col,
                },
                end,
            },
            children: Vec::new(),
            filename: self.filename(),
        };

        if opens_block {
            self.opened_tags.push(token);
        } else {
            self.consume_node(Token::Tag(token));
        }

        Ok(())
    }

    /// Adds a token to the children of the most recent open tag, or to the top level.
    fn consume_node(&mut self, token: Token) {
        match self.opened_tags.last_mut() {
            Some(tag) => tag.children.push(token),
            None => self.tokens.push(token),
        }
    }

    /// Adds the line break that ends the previous line, unless this is the first line or the
    /// break must be dropped.
    fn push_new_line(&mut self) {
        if self.line == 1 {
            return;
        }

        if self.drop_new_line {
            self.drop_new_line = false;
            return;
        }

        self.consume_node(Token::NewLine(NewLineToken {
            line: self.line - 1,
            filename: self.filename(),
        }));
    }

    /// Returns the error for what is still open at the end of the template.
    fn check_for_errors(&self) -> Result<(), LexerError> {
        if let Some(TagStatement { tag, .. }) = &self.tag_statement {
            return Err(LexerError::UnclosedParen {
                line: tag.line,
                col: tag.col,
                filename: self.filename(),
            });
        }

        if let Some(MustacheStatement { scanner, .. }) = &self.mustache_statement {
            return Err(LexerError::UnclosedCurlyBrace {
                line: scanner.loc.line,
                col: scanner.loc.col,
                filename: self.filename(),
            });
        }

        if let Some(tag) = self.opened_tags.last() {
            return Err(LexerError::UnclosedTag {
                tag: tag.properties.name.clone(),
                line: tag.loc.start.line,
                col: tag.loc.start.col,
                filename: tag.filename.clone(),
            });
        }

        Ok(())
    }

    fn raw_node(&self, text: &[char]) -> Token {
        Token::Raw(RawToken {
            value: text.iter().collect(),
            line: self.line,
            filename: self.filename(),
        })
    }

    fn filename(&self) -> String {
        self.options.filename().to_string()
    }
}

/// Returns the kind of a mustache statement that is not a comment.
fn mustache_kind(mustache: &RuntimeMustache) -> MustacheKind {
    match (mustache.safe, mustache.escaped) {
        (true, true) => MustacheKind::EscapedSafeMustache,
        (true, false) => MustacheKind::SafeMustache,
        (false, true) => MustacheKind::EscapedMustache,
        (false, false) => MustacheKind::Mustache,
    }
}
