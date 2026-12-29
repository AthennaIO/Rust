//! The tag definitions and the options given to the [`Tokenizer`](super::Tokenizer).

use std::collections::HashMap;
use std::fmt;

/// How the tokenizer reads a tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) struct TagDefinition {
    /// The tag has children and is closed by `@end` or `@end<name>`, unless it is written as
    /// `@!name(...)`.
    pub block: bool,
    /// The tag takes arguments between parentheses, which must open on the line of the tag.
    pub seekable: bool,
    /// The line break after the tag is dropped, as if the tag ended with `~`.
    pub no_new_line: bool,
}

/// The tags known by the tokenizer, by name.
///
/// A `@word` that is neither in the table nor claimed by
/// [`TokenizerOptions::with_claim_tag`] stays raw text.
pub(crate) type Tags = HashMap<String, TagDefinition>;

/// A function that rewrites a line of the template.
type OnLine<'a> = dyn Fn(&str) -> String + 'a;

/// A function that defines a tag missing from the [`Tags`] table, by name.
pub(crate) type ClaimTag<'a> = dyn Fn(&str) -> Option<TagDefinition> + 'a;

/// The options of the [`Tokenizer`](super::Tokenizer).
pub(crate) struct TokenizerOptions<'a> {
    filename: String,
    on_line: Option<Box<OnLine<'a>>>,
    claim_tag: Option<Box<ClaimTag<'a>>>,
}

impl<'a> TokenizerOptions<'a> {
    /// Creates the options for a template file, whose name goes in every token and error.
    pub(crate) fn new(filename: impl Into<String>) -> Self {
        Self {
            filename: filename.into(),
            on_line: None,
            claim_tag: None,
        }
    }

    /// Sets a function that rewrites each line of the template before it is read.
    #[cfg(test)]
    pub(crate) fn with_on_line(mut self, on_line: impl Fn(&str) -> String + 'a) -> Self {
        self.on_line = Some(Box::new(on_line));
        self
    }

    /// Sets a function that defines the tags missing from the [`Tags`] table, by name.
    ///
    /// It is called for each `@name` that the table does not have. When it returns `None`,
    /// the `@name` stays raw text.
    pub(crate) fn with_claim_tag(
        mut self,
        claim_tag: impl Fn(&str) -> Option<TagDefinition> + 'a,
    ) -> Self {
        self.claim_tag = Some(Box::new(claim_tag));
        self
    }

    /// Returns the name of the template file.
    pub(crate) fn filename(&self) -> &str {
        &self.filename
    }

    /// Runs the line through the `on_line` function, when there is one.
    pub(crate) fn transform_line(&self, line: &str) -> Vec<char> {
        match &self.on_line {
            Some(on_line) => on_line(line).chars().collect(),
            None => line.chars().collect(),
        }
    }

    /// Returns the `claim_tag` function, when there is one.
    pub(crate) fn claim_tag(&self) -> Option<&ClaimTag<'a>> {
        self.claim_tag.as_deref()
    }
}

impl fmt::Debug for TokenizerOptions<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TokenizerOptions")
            .field("filename", &self.filename)
            .field(
                "on_line",
                &self.on_line.as_ref().map(|_| "Fn(&str) -> String"),
            )
            .field(
                "claim_tag",
                &self
                    .claim_tag
                    .as_ref()
                    .map(|_| "Fn(&str) -> Option<TagDefinition>"),
            )
            .finish()
    }
}
