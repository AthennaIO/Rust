//! The code of the project as the map needs it: its types, its functions and the names that
//! each file imports. Nothing is compiled, so a name is only followed when it is certain.

use std::collections::{HashMap, HashSet};

use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use super::reader::Reader;
use crate::lint::Source;

/// What an attribute of Athenna makes of a struct.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    Controller,
    Service,
    Middleware,
    Provider,
    Command,
    Other,
}

impl Kind {
    pub(super) fn of(attribute: &str) -> Option<Self> {
        Some(match attribute {
            "controller" => Self::Controller,
            "service" => Self::Service,
            "middleware" | "interceptor" | "terminator" => Self::Middleware,
            "provider" => Self::Provider,
            "command" => Self::Command,
            _ => return None,
        })
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Controller => "controller",
            Self::Service => "service",
            Self::Middleware => "middleware",
            Self::Provider => "provider",
            Self::Command => "command",
            Self::Other => "type",
        }
    }
}

/// A struct, an enum or a trait of the project.
pub(super) struct Type<'a> {
    pub(super) name: String,
    pub(super) kind: Kind,
    /// The name that the attribute gives, as `auth` or `orders:close`.
    pub(super) alias: Option<String>,
    pub(super) file: usize,
    pub(super) line: usize,
    pub(super) is_trait: bool,
    pub(super) fields: HashMap<String, &'a syn::Type>,
    /// The functions of its `impl` blocks, by name.
    pub(super) functions: HashMap<String, usize>,
    /// The traits of the project that it has, whose functions it may use as they are.
    pub(super) traits: Vec<usize>,
    /// The names that stand for a type, as the `T` of `Keeps<T>`.
    pub(super) generics: Vec<String>,
    /// It gives the functions of another type.
    pub(super) has_deref: bool,
    /// A middleware that every request runs.
    pub(super) is_global: bool,
}

pub(super) struct Function<'a> {
    pub(super) name: String,
    pub(super) owner: Option<usize>,
    pub(super) file: usize,
    pub(super) line: usize,
    pub(super) signature: &'a syn::Signature,
    pub(super) body: &'a syn::Block,
    /// It has `#[routes]`.
    pub(super) is_routes: bool,
}

pub(super) struct File<'a> {
    pub(super) source: &'a Source,
    package: String,
    module: String,
    /// What each name of a `use` is, with its module: `find` is `("orders", "find")`.
    imports: HashMap<String, (String, String)>,
    pub(super) constants: HashMap<String, String>,
}

pub(super) struct Code<'a> {
    pub(super) files: Vec<File<'a>>,
    pub(super) types: Vec<Type<'a>>,
    pub(super) functions: Vec<Function<'a>>,
    /// The indexes of each name, so a large project takes no longer.
    type_names: HashMap<String, Vec<usize>>,
    function_names: HashMap<String, Vec<usize>>,
    /// The functions of the types and of the traits.
    method_names: HashMap<String, Vec<usize>>,
    /// The ones of `macro_rules!`, whose code is not read.
    pub(super) macros: HashSet<String>,
    /// `Repo` of `type Repo = Orders`, with the real name.
    pub(super) aliases: HashMap<String, String>,
}

/// What an expression is, as far as the code says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ty {
    Known(usize),
    /// Of Athenna, of another library or of Rust.
    External,
    Unknown,
}

impl<'a> Code<'a> {
    pub(super) fn read(sources: &'a [Source]) -> Self {
        let mut code = Self {
            files: Vec::new(),
            types: Vec::new(),
            functions: Vec::new(),
            type_names: HashMap::new(),
            function_names: HashMap::new(),
            method_names: HashMap::new(),
            macros: HashSet::new(),
            aliases: HashMap::new(),
        };
        let mut blocks = Vec::new();
        let mut traits = Vec::new();

        for (index, source) in sources.iter().enumerate() {
            let mut reader = Reader {
                file: index,
                source,
                code: &mut code,
                blocks: &mut blocks,
                traits: &mut traits,
                imports: HashMap::new(),
                constants: HashMap::new(),
            };

            reader.visit_file(&source.syntax);

            let (imports, constants) = (reader.imports, reader.constants);

            code.files.push(File {
                source,
                package: package(&source.path),
                module: module(&source.path),
                imports,
                constants,
            });
        }

        for (index, one) in code.types.iter().enumerate() {
            let names = code.type_names.entry(one.name.clone());

            names.or_default().push(index);
        }

        for (index, one) in code.functions.iter().enumerate() {
            let names = code.function_names.entry(one.name.clone());

            names.or_default().push(index);
        }

        for (owner, item) in traits {
            code.add_trait(owner, item);
        }

        for (file, block) in blocks {
            code.add_block(file, block);
        }

        code
    }

    /// Add the functions of a trait that have a body.
    fn add_trait(&mut self, owner: usize, item: &'a syn::ItemTrait) {
        for item in &item.items {
            if let syn::TraitItem::Fn(function) = item
                && let Some(body) = &function.default
            {
                self.add_function(owner, self.types[owner].file, &function.sig, body);
            }
        }
    }

    fn add_function(
        &mut self,
        owner: usize,
        file: usize,
        signature: &'a syn::Signature,
        body: &'a syn::Block,
    ) {
        let index = self.functions.len();
        let name = signature.ident.to_string();

        self.functions.push(Function {
            name: name.clone(),
            owner: Some(owner),
            file,
            line: line(&signature.ident),
            signature,
            body,
            is_routes: false,
        });
        self.types[owner].functions.insert(name.clone(), index);
        self.method_names.entry(name).or_default().push(index);
    }

    /// The function of a type with this name, or the one that a trait gives to it.
    pub(super) fn method(&self, owner: usize, name: &str) -> Option<usize> {
        let one = &self.types[owner];
        let given = || {
            one.traits
                .iter()
                .find_map(|index| self.types[*index].functions.get(name))
        };

        one.functions.get(name).or_else(given).copied()
    }

    /// Add the functions of an `impl`, which may be in another file than its type.
    fn add_block(&mut self, file: usize, block: &'a syn::ItemImpl) {
        let Some(name) = last_name(&block.self_ty) else {
            return;
        };
        let Some(owner) = self.find_type(&name, file) else {
            return;
        };

        let trait_name = block
            .trait_
            .as_ref()
            .and_then(|(_, path, _)| path.segments.last());

        self.types[owner].has_deref |= trait_name.is_some_and(|name| name.ident == "Deref");

        let given = trait_name.and_then(|name| {
            let name = name.ident.to_string();

            self.find_type(&name, file)
        });

        self.types[owner].traits.extend(given);

        for item in &block.items {
            if let syn::ImplItem::Fn(function) = item {
                self.add_function(owner, file, &function.sig, &function.block);
            }
        }
    }

    /// The type that a name means in a file, or nothing when two may be the one.
    pub(super) fn find_type(&self, name: &str, file: usize) -> Option<usize> {
        let (module, name) = self.import(name, file);
        let name = self.aliases.get(&name).unwrap_or(&name);
        let all = self.type_names.get(name)?;

        self.closest(all, file, module, |index| self.types[index].file)
    }

    /// The function without a type that a name means in a file. `module` is the one before
    /// the name, as in `money::format()`.
    pub(super) fn find_function(
        &self,
        name: &str,
        module: Option<&str>,
        file: usize,
    ) -> Option<usize> {
        let (imported, name) = self.import(name, file);
        let module = module
            .filter(|module| !["self", "crate", "super"].contains(module))
            .or(imported);
        let all = self.function_names.get(&name)?;
        let found = self.closest(all, file, module, |index| self.functions[index].file)?;
        let is_here = self.functions[found].file == file;

        // Without a module, a name that nobody imported is of a closure or of a library.
        (is_here || module.is_some()).then_some(found)
    }

    fn import(&self, name: &str, file: usize) -> (Option<&str>, String) {
        match self.files.get(file).and_then(|file| file.imports.get(name)) {
            Some((module, real)) => (Some(module), real.clone()),
            None => (None, name.to_string()),
        }
    }

    fn closest(
        &self,
        all: &[usize],
        file: usize,
        module: Option<&str>,
        file_of: impl Fn(usize) -> usize,
    ) -> Option<usize> {
        let only = |keep: &dyn Fn(usize) -> bool| {
            let mut found = all.iter().copied().filter(|index| keep(file_of(*index)));

            found.next().filter(|_| found.next().is_none())
        };
        let same_package = |other: usize| {
            let package = self.files.get(file).map(|file| &file.package);

            self.files.get(other).map(|file| &file.package) == package
        };

        only(&|other| other == file && module.is_none())
            .or_else(|| only(&|other| Some(self.module(other)) == module && same_package(other)))
            .or_else(|| only(&|other| Some(self.module(other)) == module))
            .or_else(|| only(&same_package))
            .or_else(|| only(&|_| true))
    }

    fn module(&self, file: usize) -> &str {
        self.files.get(file).map_or("", |file| &file.module)
    }

    /// The type of the project inside a type, as `Order` in `Result<Vec<Order>>`.
    pub(super) fn type_inside(&self, ty: &syn::Type, owner: Option<usize>, file: usize) -> Ty {
        let mut names = Names(Vec::new());

        names.visit_type(ty);

        let mut found: Vec<usize> = names
            .0
            .iter()
            .filter_map(|name| match name.as_str() {
                "Self" => owner,
                name => self.find_type(name, file),
            })
            .collect();

        found.dedup();

        // Two types with this name, or the `T` of a generic.
        let is_open = |name: &String| {
            let (_, real) = self.import(name, file);
            let is_generic = name.len() == 1 && name.chars().all(char::is_uppercase);

            is_generic
                || (self.type_names.contains_key(&real) && self.find_type(name, file).is_none())
        };

        match found[..] {
            [] if names.0.iter().any(is_open) => Ty::Unknown,
            [] => Ty::External,
            [only] => Ty::Known(only),
            _ => Ty::Unknown,
        }
    }

    pub(super) fn returns(&self, function: usize) -> Ty {
        let function = &self.functions[function];

        match &function.signature.output {
            syn::ReturnType::Type(_, ty) => self.type_inside(ty, function.owner, function.file),
            syn::ReturnType::Default => Ty::External,
        }
    }

    /// The functions without a type that have a name, in any file.
    pub(super) fn named(&self, name: &str, file: usize) -> &[usize] {
        let (_, name) = self.import(name, file);

        self.function_names.get(&name).map_or(&[], Vec::as_slice)
    }

    /// The functions of the types with a name.
    pub(super) fn methods(&self, name: &str) -> &[usize] {
        self.method_names.get(name).map_or(&[], Vec::as_slice)
    }

    /// The name of a function with its type, or with its file when it has none.
    pub(super) fn name(&self, function: usize) -> String {
        let function = &self.functions[function];
        let owner = match function.owner {
            Some(owner) => &self.types[owner].name,
            None => self.module(function.file),
        };

        format!("{owner}::{}", function.name)
    }

    pub(super) fn path(&self, file: usize) -> &str {
        &self.files[file].source.path
    }
}

/// The names of a type, as `Result`, `Vec` and `Order`.
struct Names(Vec<String>);

impl Visit<'_> for Names {
    fn visit_path(&mut self, path: &syn::Path) {
        if let Some(last) = path.segments.last() {
            self.0.push(last.ident.to_string());
        }

        visit::visit_path(self, path);
    }
}

pub(super) fn last_name(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(path) => Some(path.path.segments.last()?.ident.to_string()),
        _ => None,
    }
}

/// The text of `"orders"` and `&"orders"`.
pub(super) fn text_of(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(text),
            ..
        }) => Some(text.value()),
        syn::Expr::Reference(reference) => text_of(&reference.expr),
        _ => None,
    }
}

pub(super) fn line(item: &impl Spanned) -> usize {
    item.span().start().line
}

/// `crates/shop` in `crates/shop/src/orders.rs`.
fn package(path: &str) -> String {
    let package = path.split_once("src/").map_or("", |(package, _)| package);

    package.to_string()
}

/// `orders` in `src/orders.rs` and in `src/orders/mod.rs`.
fn module(path: &str) -> String {
    let path = path.strip_suffix("/mod.rs").unwrap_or(path);
    let name = path.rsplit('/').next().unwrap_or(path);

    name.trim_end_matches(".rs").to_string()
}
