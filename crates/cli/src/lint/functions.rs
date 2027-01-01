//! The functions of a file, in one shape: free, of an `impl` or of a trait.

use syn::visit::{self, Visit};

/// A function with a body.
pub(crate) struct Function<'a> {
    pub(crate) attributes: &'a [syn::Attribute],
    pub(crate) signature: &'a syn::Signature,
    pub(crate) body: &'a syn::Block,
}

impl Function<'_> {
    pub(crate) fn line(&self) -> usize {
        self.signature.ident.span().start().line
    }

    pub(crate) fn name(&self) -> String {
        self.signature.ident.to_string()
    }

    /// Whether an attribute marks it as a test: `#[test]`, `#[tokio::test]` or `#[athenna::test]`.
    pub(crate) fn is_test(&self) -> bool {
        self.attributes.iter().any(|attribute| {
            let last = attribute.path().segments.last();

            last.is_some_and(|segment| segment.ident == "test")
        })
    }
}

/// Every function of the file, with the ones inside others.
pub(crate) fn functions(syntax: &syn::File) -> Vec<Function<'_>> {
    let mut list = List::default();

    list.visit_file(syntax);

    list.functions
}

#[derive(Default)]
struct List<'a> {
    functions: Vec<Function<'a>>,
}

impl<'a> List<'a> {
    fn add(
        &mut self,
        attributes: &'a [syn::Attribute],
        signature: &'a syn::Signature,
        body: &'a syn::Block,
    ) {
        self.functions.push(Function {
            attributes,
            signature,
            body,
        });
    }
}

impl<'a> Visit<'a> for List<'a> {
    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        self.add(&item.attrs, &item.sig, &item.block);
        visit::visit_item_fn(self, item);
    }

    fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
        self.add(&item.attrs, &item.sig, &item.block);
        visit::visit_impl_item_fn(self, item);
    }

    fn visit_trait_item_fn(&mut self, item: &'a syn::TraitItemFn) {
        if let Some(body) = &item.default {
            self.add(&item.attrs, &item.sig, body);
        }

        visit::visit_trait_item_fn(self, item);
    }
}
