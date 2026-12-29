//! The errors raised while tokenizing a template.

/// An error found while tokenizing a template.
///
/// The message, line, column and code of each variant are the ones edge-lexer reports. Columns
/// count chars and start at 0.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum LexerError {
    /// There is content after the closing `)` of a tag, such as
    /// `@if(username) Hello {{ username }}`. The content of a block tag goes on the next lines.
    #[error("Unexpected token \"{chars}\"")]
    CannotSeekStatement {
        /// The content after the closing `)`, as written.
        chars: String,
        /// The line of the closing `)`.
        line: usize,
        /// The column after the closing `)`.
        col: usize,
        /// The name of the template file.
        filename: String,
    },

    /// The arguments of a tag were opened with `(` and never closed with `)`.
    #[error("Missing token \")\"")]
    UnclosedParen {
        /// The line of the tag.
        line: usize,
        /// The column after the opening `(`.
        col: usize,
        /// The name of the template file.
        filename: String,
    },

    /// A tag that takes arguments has no `(` right after its name, such as `@if username`.
    #[error("Missing token \"(\"")]
    UnopenedParen {
        /// The line of the tag.
        line: usize,
        /// The column after the name of the tag and up to two spaces.
        col: usize,
        /// The name of the template file.
        filename: String,
    },

    /// A mustache statement or a comment was opened and never closed.
    #[error("Missing token \"}}\"")]
    UnclosedCurlyBrace {
        /// The last line read before the template ended.
        line: usize,
        /// The column where the scan of that line started.
        col: usize,
        /// The name of the template file.
        filename: String,
    },

    /// A block tag was opened and never closed with `@end` or `@end<name>`.
    #[error("Unclosed tag {tag}")]
    UnclosedTag {
        /// The name of the tag.
        tag: String,
        /// The line of the tag.
        line: usize,
        /// The column after the opening `(` of the tag.
        col: usize,
        /// The name of the template file.
        filename: String,
    },

    /// A block tag opened inside too many others.
    #[error("The tag {tag} is nested too deeply")]
    NestedTooDeeply {
        /// The name of the tag.
        tag: String,
        /// The line of the tag.
        line: usize,
        /// The column after the opening `(` of the tag.
        col: usize,
        /// The name of the template file.
        filename: String,
    },
}

impl LexerError {
    /// Returns the code of the error, the same as edge-lexer, such as `E_UNCLOSED_TAG`.
    #[cfg(test)]
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::CannotSeekStatement { .. } => "E_CANNOT_SEEK_STATEMENT",
            Self::UnclosedParen { .. } => "E_UNCLOSED_PAREN",
            Self::UnopenedParen { .. } => "E_UNOPENED_PAREN",
            Self::UnclosedCurlyBrace { .. } => "E_UNCLOSED_CURLY_BRACE",
            Self::UnclosedTag { .. } => "E_UNCLOSED_TAG",
            Self::NestedTooDeeply { .. } => "E_NESTED_TOO_DEEPLY",
        }
    }

    /// Returns the line where the error was found, starting at 1.
    pub(crate) fn line(&self) -> usize {
        match self {
            Self::CannotSeekStatement { line, .. }
            | Self::UnclosedParen { line, .. }
            | Self::UnopenedParen { line, .. }
            | Self::UnclosedCurlyBrace { line, .. }
            | Self::UnclosedTag { line, .. }
            | Self::NestedTooDeeply { line, .. } => *line,
        }
    }

    /// Returns the column where the error was found, starting at 0 and counted in chars.
    pub(crate) fn col(&self) -> usize {
        match self {
            Self::CannotSeekStatement { col, .. }
            | Self::UnclosedParen { col, .. }
            | Self::UnopenedParen { col, .. }
            | Self::UnclosedCurlyBrace { col, .. }
            | Self::UnclosedTag { col, .. }
            | Self::NestedTooDeeply { col, .. } => *col,
        }
    }
}
