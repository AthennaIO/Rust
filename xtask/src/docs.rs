//! The compiler already refuses a public item without a description. This adds the
//! two rules it does not have: every public function shows an example, and two
//! functions of the same type never share the same description.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use quote::ToTokens;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Attribute, Expr, ImplItemFn, ItemFn, ItemImpl, ItemMod, ItemTrait, Lit, Meta, Signature,
};
use syn::{TraitItemFn, Visibility};

use crate::Result;

pub fn check(crates: &Path) -> Result<Vec<String>> {
    let mut problems = Vec::new();

    for folder in crate::folders(crates)? {
        check_folder(&folder.join("src"), &mut problems)?;
    }

    Ok(problems)
}

fn check_folder(folder: &Path, problems: &mut Vec<String>) -> Result {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();

        if path.is_dir() {
            check_folder(&path, problems)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let found = check_source(&fs::read_to_string(&path)?)?;

            problems.extend(found.into_iter().map(|(line, text)| {
                format!(
                    "{}:{line} {text}",
                    path.canonicalize().unwrap_or(path.clone()).display()
                )
            }));
        }
    }

    Ok(())
}

fn check_source(source: &str) -> Result<Vec<(usize, String)>> {
    let mut visitor = Visitor::default();

    visitor.visit_file(&syn::parse_file(source)?);

    Ok(visitor.problems)
}

#[derive(Default)]
struct Visitor {
    problems: Vec<(usize, String)>,
    /// The type or trait that is being read. Empty in a function outside of both.
    owner: String,
    /// First paragraph of each function already seen, together with its owner. A type may
    /// have more than one `impl`.
    descriptions: HashMap<(String, String), String>,
}

impl Visitor {
    fn check(&mut self, signature: &Signature, attributes: &[Attribute]) {
        let docs = docs(attributes);
        let name = signature.ident.to_string();
        let line = signature.span().start().line;

        if is_hidden(attributes) {
            return;
        }

        if !has_tested_example(&docs) {
            self.problems.push((
                line,
                format!("`{name}` has no example that compiles. Blocks with `ignore` or `text` do not count."),
            ));
        }

        let description = docs
            .trim()
            .split("\n\n")
            .next()
            .unwrap_or_default()
            .trim()
            .to_string();

        if description.is_empty() || self.owner.is_empty() {
            return;
        }

        let key = (self.owner.clone(), description);

        if let Some(other) = self.descriptions.insert(key, name.clone()) {
            self.problems.push((
                line,
                format!("`{name}` has the same description as `{other}`. Say how they differ."),
            ));
        }
    }
}

impl<'ast> Visit<'ast> for Visitor {
    fn visit_item_mod(&mut self, item: &'ast ItemMod) {
        let is_test = item.attrs.iter().any(|attribute| {
            matches!(&attribute.meta, Meta::List(list)
                if list.path.is_ident("cfg") && list.tokens.to_string() == "test")
        });

        if !is_test {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast ItemFn) {
        if matches!(item.vis, Visibility::Public(_)) {
            self.owner.clear();
            self.check(&item.sig, &item.attrs);
        }
    }

    fn visit_item_impl(&mut self, item: &'ast ItemImpl) {
        self.owner = item.self_ty.to_token_stream().to_string();

        // `impl Trait for Type` gets its docs from the trait.
        if item.trait_.is_none() {
            visit::visit_item_impl(self, item);
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast ImplItemFn) {
        if matches!(item.vis, Visibility::Public(_)) {
            self.check(&item.sig, &item.attrs);
        }
    }

    fn visit_item_trait(&mut self, item: &'ast ItemTrait) {
        self.owner = item.ident.to_string();

        // The methods of a hidden trait are hidden too.
        if matches!(item.vis, Visibility::Public(_)) && !is_hidden(&item.attrs) {
            visit::visit_item_trait(self, item);
        }
    }

    fn visit_trait_item_fn(&mut self, item: &'ast TraitItemFn) {
        self.check(&item.sig, &item.attrs);
    }
}

fn docs(attributes: &[Attribute]) -> String {
    let lines = attributes
        .iter()
        .filter_map(|attribute| match &attribute.meta {
            Meta::NameValue(meta) if meta.path.is_ident("doc") => match &meta.value {
                Expr::Lit(literal) => match &literal.lit {
                    Lit::Str(text) => Some(text.value().trim().to_string()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        });

    lines.collect::<Vec<_>>().join("\n")
}

/// Tell if there is a code block that `cargo test --doc` compiles.
fn has_tested_example(docs: &str) -> bool {
    let mut is_open = false;

    docs.lines()
        .filter_map(|line| line.strip_prefix("```"))
        .any(|language| {
            is_open = !is_open;

            // Rustdoc splits the words by commas and by spaces.
            is_open
                && language.split([',', ' ', '\t']).all(|word| {
                    matches!(
                        word,
                        "" | "rust" | "no_run" | "should_panic" | "standalone_crate"
                    )
                })
        })
}

fn is_hidden(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        matches!(&attribute.meta, Meta::List(list)
            if list.path.is_ident("doc") && list.tokens.to_string() == "hidden")
    })
}

#[cfg(test)]
mod tests {
    use super::check_source;

    fn problems(source: &str) -> Vec<String> {
        check_source(source)
            .unwrap()
            .into_iter()
            .map(|(_, text)| text)
            .collect()
    }

    #[test]
    fn accepts_a_function_with_an_example() {
        assert!(
            problems("/// Add.\n///\n/// ```\n/// add();\n/// ```\npub fn add() {}").is_empty()
        );
    }

    #[test]
    fn refuses_a_function_without_an_example() {
        assert_eq!(
            problems("/// Add.\npub fn add() {}"),
            ["`add` has no example that compiles. Blocks with `ignore` or `text` do not count."]
        );
    }

    #[test]
    fn refuses_an_example_that_is_never_compiled() {
        for language in ["ignore", "text", "no_run,ignore", "toml"] {
            let source =
                format!("/// Add.\n///\n/// ```{language}\n/// add();\n/// ```\npub fn add() {{}}");

            assert_eq!(problems(&source).len(), 1, "{language}");
        }

        assert!(
            problems("/// Add.\n///\n/// ```no_run\n/// add();\n/// ```\npub fn add() {}")
                .is_empty()
        );
    }

    #[test]
    fn refuses_methods_with_the_same_description() {
        let source = "impl Query {
            /// Average of a column.
            ///
            /// ```
            /// avg();
            /// ```
            pub fn avg(&self) {}

            /// Average of a column.
            ///
            /// ```
            /// avg_distinct();
            /// ```
            pub fn avg_distinct(&self) {}
        }";

        assert_eq!(
            problems(source),
            ["`avg_distinct` has the same description as `avg`. Say how they differ."]
        );
    }

    #[test]
    fn finds_the_same_description_in_another_impl_of_the_type() {
        let method = |owner: &str, name: &str| {
            format!(
                "impl {owner} {{ /// Save.\n///\n/// ```\n/// a();\n/// ```\npub fn {name}() {{}} }}"
            )
        };

        assert_eq!(
            problems(&[method("User", "a"), method("User", "b")].concat()).len(),
            1
        );
        assert!(problems(&[method("User", "a"), method("Post", "a")].concat()).is_empty());
    }

    #[test]
    fn checks_the_methods_of_public_traits() {
        assert_eq!(
            problems("pub trait Model { /// Save.\n fn save(&self); }").len(),
            1
        );
        assert!(problems("trait Internal { /// Save.\n fn save(&self); }").is_empty());
    }

    #[test]
    fn ignores_what_a_project_cannot_see() {
        assert!(problems("fn private() {} pub(crate) fn internal() {}").is_empty());
        assert!(problems("#[doc(hidden)]\npub fn used_by_macros() {}").is_empty());
        assert!(
            problems("/// Used by macros.\n#[doc(hidden)]\npub trait Hidden {\n/// A.\nfn a();\n}")
                .is_empty()
        );
        assert!(problems("#[cfg(test)]\nmod tests { pub fn helper() {} }").is_empty());
        assert!(problems("impl Clone for User { fn clone(&self) -> Self { User } }").is_empty());
    }
}
