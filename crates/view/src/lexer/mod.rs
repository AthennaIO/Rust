//! The lexer of the Edge template engine: it converts the text of a template into tokens.
//!
//! Ported from [edge-lexer](https://github.com/edge-js/lexer) 6.0.5: MIT License, Copyright
//! 2021 Harminder Virk, contributors. The whole notice is in `LICENSE-EDGE.md` of this crate. It knows the
//! syntax of Edge but not JavaScript: the arguments of tags and the expressions of mustache
//! statements are kept as raw text, to be parsed later.
//!
//! | Syntax                         | Token                                          |
//! | ------------------------------ | ---------------------------------------------- |
//! | text                           | [`Token::Raw`]                                 |
//! | line break                     | [`Token::NewLine`]                             |
//! | `{{-- comment --}}`            | [`Token::Comment`]                             |
//! | `{{ expression }}`             | [`Token::Mustache`], [`MustacheKind::Mustache`] |
//! | `{{{ expression }}}`           | [`MustacheKind::SafeMustache`]                 |
//! | `@{{ expression }}`            | [`MustacheKind::EscapedMustache`]              |
//! | `@{{{ expression }}}`          | [`MustacheKind::EscapedSafeMustache`]          |
//! | `@name(arguments)`             | [`Token::Tag`], [`TagKind::Tag`]               |
//! | `@@name(arguments)`            | [`TagKind::EscapedTag`]                        |
//! | `@!name(arguments)`            | a tag with [`TagProps::selfclosed`]            |
//!
//! A tag is only recognized at the start of a line, and only when it is in the [`Tags`] table
//! or claimed by [`TokenizerOptions::with_claim_tag`]. A block tag keeps the tokens up to its
//! `@end<name>` or `@end` in its `children`. A `~` at the end of a tag line drops the line
//! break that follows it.

mod detector;
mod error;
mod options;
mod scanner;
mod text;
mod token;
mod tokenizer;

pub(crate) use error::LexerError;
pub(crate) use options::{TagDefinition, Tags, TokenizerOptions};
#[cfg(test)]
pub(crate) use token::{
    CommentToken, LexerLoc, MustacheProps, NewLineToken, Position, RawToken, TagProps,
};
pub(crate) use token::{MustacheKind, MustacheToken, TagKind, TagToken, Token};
pub(crate) use tokenizer::Tokenizer;

#[cfg(test)]
mod tests;
