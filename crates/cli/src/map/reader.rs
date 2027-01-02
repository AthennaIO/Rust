//! What one file declares: its types, its functions, what it imports and its texts.

use std::collections::HashMap;

use quote::ToTokens;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use super::code::{Code, Function, Kind, Type, last_name, line, text_of};
use crate::lint::Source;

/// Reads the items of one file, also inside its modules.
pub(super) struct Reader<'a, 'c> {
    pub(super) file: usize,
    pub(super) source: &'a Source,
    pub(super) code: &'c mut Code<'a>,
    pub(super) blocks: &'c mut Vec<(usize, &'a syn::ItemImpl)>,
    pub(super) traits: &'c mut Vec<(usize, &'a syn::ItemTrait)>,
    pub(super) imports: HashMap<String, (String, String)>,
    pub(super) constants: HashMap<String, String>,
}

impl<'a> Reader<'a, '_> {
    fn add_type(
        &mut self,
        name: &syn::Ident,
        attributes: &[syn::Attribute],
        fields: Option<&'a syn::Fields>,
        is_trait: bool,
    ) {
        let (kind, alias) = kind(attributes);
        let fields = fields.into_iter().flatten().filter_map(|field| {
            let name = field.ident.as_ref()?;

            Some((name.to_string(), &field.ty))
        });

        self.code.types.push(Type {
            name: name.to_string(),
            kind,
            alias,
            file: self.file,
            line: line(name),
            is_trait,
            fields: fields.collect(),
            functions: HashMap::new(),
            traits: Vec::new(),
            generics: Vec::new(),
            has_deref: false,
            is_global: is_global(attributes),
        });
    }

    fn add_function(&mut self, item: &'a syn::ItemFn) {
        // A `use` may be inside the function.
        for one in &item.block.stmts {
            if let syn::Stmt::Item(syn::Item::Use(item)) = one {
                self.add_imports(&item.tree, "crate");
            }
        }

        self.code.functions.push(Function {
            name: item.sig.ident.to_string(),
            owner: None,
            file: self.file,
            line: line(&item.sig.ident),
            signature: &item.sig,
            body: &item.block,
            is_routes: item.attrs.iter().any(|one| attribute(one) == "routes"),
        });
    }

    fn add_imports(&mut self, tree: &syn::UseTree, module: &str) {
        match tree {
            syn::UseTree::Path(path) => self.add_imports(&path.tree, &path.ident.to_string()),
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    self.add_imports(tree, module);
                }
            }
            syn::UseTree::Name(name) => {
                let name = name.ident.to_string();

                self.imports
                    .insert(name.clone(), (module.to_string(), name));
            }
            syn::UseTree::Rename(rename) => {
                let real = (module.to_string(), rename.ident.to_string());

                self.imports.insert(rename.rename.to_string(), real);
            }
            syn::UseTree::Glob(_) => {}
        }
    }
}

impl<'a> Visit<'a> for Reader<'a, '_> {
    fn visit_item(&mut self, item: &'a syn::Item) {
        if self.source.in_test(item.span().start().line) {
            return;
        }

        match item {
            syn::Item::Struct(item) => {
                self.add_type(&item.ident, &item.attrs, Some(&item.fields), false);

                if let Some(last) = self.code.types.last_mut() {
                    let names = item.generics.type_params().map(|one| one.ident.to_string());

                    last.generics.extend(names);
                }
            }
            syn::Item::Enum(item) => self.add_type(&item.ident, &item.attrs, None, false),
            syn::Item::Trait(item) => {
                self.add_type(&item.ident, &item.attrs, None, true);
                self.traits.push((self.code.types.len() - 1, item));
            }
            syn::Item::Impl(item) => self.blocks.push((self.file, item)),
            syn::Item::Use(item) => self.add_imports(&item.tree, "crate"),
            syn::Item::Const(item) => {
                if let Some(text) = text_of(&item.expr) {
                    self.constants.insert(item.ident.to_string(), text);
                }
            }
            syn::Item::Type(item) => {
                if let Some(real) = last_name(&item.ty) {
                    self.code.aliases.insert(item.ident.to_string(), real);
                }
            }
            syn::Item::Macro(item) => {
                let name = item.ident.iter().map(ToString::to_string);

                self.code.macros.extend(name);
            }
            syn::Item::Fn(item) => self.add_function(item),
            item => visit::visit_item(self, item),
        }
    }
}

fn kind(attributes: &[syn::Attribute]) -> (Kind, Option<String>) {
    for one in attributes {
        if let Some(kind) = Kind::of(&attribute(one)) {
            let tokens = one.meta.to_token_stream().to_string();
            // `#[command("orders:close")]` and `#[middleware(name = "auth")]`.
            let name = tokens.split('"').nth(1).map(ToString::to_string);

            return (kind, name);
        }
    }

    (Kind::Other, None)
}

/// `#[middleware(global)]`, also of an interceptor and of a terminator.
fn is_global(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|one| {
        let text = one.meta.to_token_stream().to_string();
        let mut words = text.split(|char: char| !char.is_alphanumeric() && char != '_');

        Kind::of(&attribute(one)) == Some(Kind::Middleware) && words.any(|word| word == "global")
    })
}

fn attribute(attribute: &syn::Attribute) -> String {
    let last = attribute.path().segments.last();

    last.map(|last| last.ident.to_string()).unwrap_or_default()
}
