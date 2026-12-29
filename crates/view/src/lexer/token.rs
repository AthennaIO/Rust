//! The tokens produced by the [`Tokenizer`](super::Tokenizer).

/// A line and column in a template.
///
/// Lines start at 1. Columns start at 0 and count chars, so they match edge-lexer for ASCII
/// templates and stay correct for accents and emoji.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) struct Position {
    /// The line, starting at 1.
    pub line: usize,
    /// The column, starting at 0, in chars.
    pub col: usize,
}

/// Where a tag, mustache or comment starts and ends.
///
/// `start` is the first char after the opening `(`, `{{`, `{{{` or `{{--`, and `end` is the
/// first char after the closing `)`, `}}`, `}}}` or `--}}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) struct LexerLoc {
    /// Where the content starts.
    pub start: Position,
    /// Where the statement ends.
    pub end: Position,
}

/// A token of an Edge template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Token {
    /// Plain text, with no tag or mustache in it.
    Raw(RawToken),
    /// A line break between two lines of the template.
    NewLine(NewLineToken),
    /// A comment written as `{{-- --}}`.
    Comment(CommentToken),
    /// A mustache statement, such as `{{ username }}`.
    Mustache(MustacheToken),
    /// A tag, such as `@if(username)` or `@include('header')`.
    Tag(TagToken),
}

/// A piece of plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawToken {
    /// The text.
    pub value: String,
    /// The line of the text.
    pub line: usize,
    /// The name of the template file.
    pub filename: String,
}

/// A line break.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NewLineToken {
    /// The line that the break ends.
    pub line: usize,
    /// The name of the template file.
    pub filename: String,
}

/// A comment written as `{{-- --}}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommentToken {
    /// The text between `{{--` and `--}}`.
    pub value: String,
    /// Where the comment starts and ends.
    pub loc: LexerLoc,
    /// The name of the template file.
    pub filename: String,
}

/// The kind of a mustache statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum MustacheKind {
    /// `{{ value }}`: the output is escaped.
    Mustache,
    /// `{{{ value }}}`: the output is not escaped.
    SafeMustache,
    /// `@{{ value }}`: kept as text and not evaluated.
    EscapedMustache,
    /// `@{{{ value }}}`: kept as text and not evaluated.
    EscapedSafeMustache,
}

impl MustacheKind {
    /// Returns true for `{{{ }}}` and `@{{{ }}}`.
    #[cfg(test)]
    pub(crate) fn is_safe(self) -> bool {
        matches!(self, Self::SafeMustache | Self::EscapedSafeMustache)
    }

    /// Returns true for `@{{ }}` and `@{{{ }}}`.
    pub(crate) fn is_escaped(self) -> bool {
        matches!(self, Self::EscapedMustache | Self::EscapedSafeMustache)
    }
}

/// The properties of a mustache statement.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct MustacheProps {
    /// The raw JavaScript expression between the braces, spaces and line breaks included.
    pub js_arg: String,
}

/// A mustache statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MustacheToken {
    /// Whether it is safe, escaped or both.
    pub kind: MustacheKind,
    /// The expression between the braces.
    pub properties: MustacheProps,
    /// Where the expression starts and the statement ends.
    pub loc: LexerLoc,
    /// The name of the template file.
    pub filename: String,
}

/// The kind of a tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TagKind {
    /// `@name(...)`.
    Tag,
    /// `@@name(...)`: kept as text and not evaluated.
    EscapedTag,
}

/// The properties of a tag.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct TagProps {
    /// The name of the tag, such as `if` or `hl.modal`.
    pub name: String,
    /// The raw JavaScript arguments between the parentheses, or empty for a tag that is not
    /// seekable.
    pub js_arg: String,
    /// True when the tag is written as `@!name(...)`.
    pub selfclosed: bool,
}

/// A tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TagToken {
    /// Whether the tag is escaped.
    pub kind: TagKind,
    /// The name, arguments and self-closing flag.
    pub properties: TagProps,
    /// Where the arguments start and the opening statement ends.
    pub loc: LexerLoc,
    /// The tokens between the opening and closing statements of a block tag.
    pub children: Vec<Token>,
    /// The name of the template file.
    pub filename: String,
}

// The helpers of edge-lexer, kept with their tests.
#[cfg(test)]
impl Token {
    /// Returns true when the token is a tag, escaped or not, with the given name.
    pub(crate) fn is_tag_named(&self, name: &str) -> bool {
        matches!(self, Self::Tag(tag) if tag.properties.name == name)
    }

    /// Returns true when the token is an escaped tag, written as `@@name(...)`.
    pub(crate) fn is_escaped_tag(&self) -> bool {
        matches!(self, Self::Tag(tag) if tag.kind == TagKind::EscapedTag)
    }

    /// Returns true when the token is a mustache statement of any kind.
    ///
    /// Comments are not mustache statements.
    pub(crate) fn is_mustache(&self) -> bool {
        matches!(self, Self::Mustache(_))
    }

    /// Returns true when the token is a safe mustache, written as `{{{ }}}` or `@{{{ }}}`.
    pub(crate) fn is_safe_mustache(&self) -> bool {
        matches!(self, Self::Mustache(mustache) if mustache.kind.is_safe())
    }

    /// Returns true when the token is an escaped mustache, written as `@{{ }}` or `@{{{ }}}`.
    pub(crate) fn is_escaped_mustache(&self) -> bool {
        matches!(self, Self::Mustache(mustache) if mustache.kind.is_escaped())
    }

    /// Returns the line and the column where the token starts.
    ///
    /// Raw text and line breaks have no column, so their column is 0.
    pub(crate) fn line_and_column(&self) -> (usize, usize) {
        match self {
            Self::Raw(raw) => (raw.line, 0),
            Self::NewLine(newline) => (newline.line, 0),
            Self::Comment(comment) => (comment.loc.start.line, comment.loc.start.col),
            Self::Mustache(mustache) => (mustache.loc.start.line, mustache.loc.start.col),
            Self::Tag(tag) => (tag.loc.start.line, tag.loc.start.col),
        }
    }
}
