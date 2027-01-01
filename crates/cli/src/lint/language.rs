//! One language in the whole project, the one it chose.

use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

use serde::Deserialize;
use syn::visit::{self, Visit};

use super::comments::{prose, without_quotes};
use super::finding::Rule;
use super::{Findings, Settings, Source, words};

/// A language that the lint knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Language {
    En,
    Pt,
    Es,
}

impl Language {
    const ALL: [Self; 3] = [Self::En, Self::Pt, Self::Es];

    fn name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Pt => "Portuguese",
            Self::Es => "Spanish",
        }
    }

    /// The words that only join others, as "when" and "quando".
    fn grammar(self) -> &'static HashSet<&'static str> {
        static WORDS: LazyLock<[HashSet<&str>; 3]> =
            LazyLock::new(|| words::GRAMMAR.map(|words| words.split_whitespace().collect()));

        &WORDS[self as usize]
    }

    /// The names of things, as "customer" and "cliente".
    fn things(self) -> &'static HashSet<&'static str> {
        static WORDS: LazyLock<[HashSet<&str>; 3]> = LazyLock::new(|| {
            [0, 1, 2].map(|column| {
                let rows = words::THINGS
                    .lines()
                    .filter_map(|row| row.split_whitespace().nth(column));

                rows.filter(|word| *word != "-").collect()
            })
        });

        &WORDS[self as usize]
    }

    fn knows(self, word: &str) -> bool {
        self.grammar().contains(word) || self.things().contains(word)
    }
}

pub(super) fn check(source: &Source, settings: &Settings, findings: &mut Findings) {
    let mut reader = Reader { settings, findings };

    for comment in &source.comments {
        reader.text(&comment.lines.join(" "), comment.line, "this comment");
    }

    for doc in &source.docs {
        reader.text(&prose(&doc.lines).join(" "), doc.line, "this description");
    }

    for part in source.path.split(['/', '.']) {
        reader.name(part, 1, "the path");
    }

    reader.visit_file(&source.syntax);
}

struct Reader<'a> {
    settings: &'a Settings,
    findings: &'a mut Findings,
}

impl Reader<'_> {
    /// Check a name: one word of another language is enough.
    fn name(&mut self, name: &str, line: usize, what: &str) {
        let found = words_of_name(name).into_iter().find_map(|word| {
            let language = self.foreign_thing(&word)?;

            Some((word, language))
        });

        if let Some((word, language)) = found {
            let message = format!("{what} `{name}` has `{word}`, in {}", language.name());

            self.findings.add(Rule::MixedLanguage, line, message);
        }
    }

    /// Check a sentence: it is in another language when more of its words are.
    fn text(&mut self, text: &str, line: usize, what: &str) {
        let text = without_quotes(text).to_lowercase();
        // A word of one letter is a variable more often than it is Portuguese. A repeated
        // one counts once.
        let words: BTreeSet<&str> = text
            .split(|char: char| !char.is_alphabetic())
            .filter(|word| word.chars().count() > 1)
            .collect();
        let ours = words
            .iter()
            .filter(|word| self.settings.language.knows(word))
            .count();

        for language in Language::ALL {
            let theirs = words
                .iter()
                .filter(|word| self.is_from(word, language, Language::knows));

            if theirs.clone().count() > ours.max(1) {
                let examples: Vec<_> = theirs.take(3).copied().collect();
                let message = format!(
                    "{what} is in {}: `{}`",
                    language.name(),
                    examples.join("`, `")
                );

                self.findings.add(Rule::MixedLanguage, line, message);

                return;
            }
        }
    }

    fn foreign_thing(&self, word: &str) -> Option<Language> {
        let is_thing = |language: Language, word: &str| {
            let things = language.things();

            things.contains(word)
                || word
                    .strip_suffix('s')
                    .is_some_and(|one| things.contains(one))
        };

        Language::ALL
            .into_iter()
            .find(|language| self.is_from(word, *language, is_thing))
    }

    fn is_from(&self, word: &str, language: Language, knows: fn(Language, &str) -> bool) -> bool {
        language != self.settings.language
            && knows(language, word)
            && !self.settings.language.knows(word)
            && !self.settings.glossary.contains(word)
    }
}

impl<'a> Visit<'a> for Reader<'_> {
    fn visit_item(&mut self, item: &'a syn::Item) {
        let name = match item {
            syn::Item::Struct(item) => Some(&item.ident),
            syn::Item::Enum(item) => Some(&item.ident),
            syn::Item::Trait(item) => Some(&item.ident),
            syn::Item::Type(item) => Some(&item.ident),
            syn::Item::Const(item) => Some(&item.ident),
            syn::Item::Static(item) => Some(&item.ident),
            syn::Item::Mod(item) => Some(&item.ident),
            _ => None,
        };

        if let Some(name) = name {
            self.name(&name.to_string(), name.span().start().line, "the name");
        }

        visit::visit_item(self, item);
    }

    fn visit_signature(&mut self, signature: &'a syn::Signature) {
        let line = signature.ident.span().start().line;

        self.name(&signature.ident.to_string(), line, "the function");
        visit::visit_signature(self, signature);
    }

    fn visit_variant(&mut self, variant: &'a syn::Variant) {
        self.name(
            &variant.ident.to_string(),
            variant.ident.span().start().line,
            "the variant",
        );
        visit::visit_variant(self, variant);
    }

    fn visit_field(&mut self, field: &'a syn::Field) {
        if let Some(name) = &field.ident {
            self.name(&name.to_string(), name.span().start().line, "the field");
        }

        visit::visit_field(self, field);
    }

    fn visit_pat_ident(&mut self, pattern: &'a syn::PatIdent) {
        self.name(
            &pattern.ident.to_string(),
            pattern.ident.span().start().line,
            "the variable",
        );
        visit::visit_pat_ident(self, pattern);
    }

    fn visit_lit_str(&mut self, text: &'a syn::LitStr) {
        self.text(&text.value(), text.span().start().line, "this text");
    }

    // The texts of `json!`, `format!` and the others are only tokens for the parser.
    fn visit_macro(&mut self, item: &'a syn::Macro) {
        self.texts(item.tokens.clone());
    }

    // A `///` is an attribute too, and was already read.
    fn visit_attribute(&mut self, attribute: &'a syn::Attribute) {
        if !attribute.path().is_ident("doc") {
            visit::visit_attribute(self, attribute);
        }
    }
}

impl Reader<'_> {
    fn texts(&mut self, tokens: proc_macro2::TokenStream) {
        for token in tokens {
            match token {
                proc_macro2::TokenTree::Group(group) => self.texts(group.stream()),
                proc_macro2::TokenTree::Literal(literal) => {
                    if let syn::Lit::Str(text) = syn::Lit::new(literal) {
                        self.visit_lit_str(&text);
                    }
                }
                _ => {}
            }
        }
    }
}

/// The words of `sharedAgenda`, `SharedAgenda`, `shared_agenda` and `SHARED_AGENDA`.
fn words_of_name(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut after_lower = false;

    for char in name.chars() {
        if !char.is_alphabetic() || (char.is_uppercase() && after_lower) {
            words.push(String::new());
        }

        if let Some(word) = words.last_mut().filter(|_| char.is_alphabetic()) {
            word.extend(char.to_lowercase());
        }

        after_lower = char.is_lowercase();
    }

    words.retain(|word| !word.is_empty());
    words
}
