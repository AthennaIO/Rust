//! What each expression is: a type of the project, something of a library, or nothing that
//! the code says. It follows the fields, the variables and what the functions return.

use std::collections::HashMap;

use quote::ToTokens;
use syn::visit::{self, Visit};

use super::code::{Code, Ty};

/// Methods that give the same value back, or what is inside it.
const SAME: &str = "as_deref as_mut as_ref borrow clone cloned copied expect first get iter iter_mut \
    into_iter last lock next ok ok_or ok_or_else pop take to_owned unwrap \
    unwrap_or_default";

/// Where the code under the walk is.
#[derive(Clone, Copy)]
pub(super) struct Place {
    pub(super) file: usize,
    pub(super) owner: Option<usize>,
}

/// Whether a type has one of these names in it, as `Arc<T>` has `T`.
pub(super) fn mentions(ty: &syn::Type, names: &[String]) -> bool {
    let text = ty.to_token_stream().to_string();
    let mut words = text.split(|char: char| !char.is_alphanumeric() && char != '_');

    words.any(|word| names.iter().any(|name| name == word))
}

/// Whether a list of names, with spaces between them, has this one.
pub(super) fn is_in(list: &str, name: &str) -> bool {
    list.split_whitespace().any(|one| one == name)
}

/// The variables that one place of the code sees.
pub(super) struct Scope<'c, 'a> {
    pub(super) code: &'c Code<'a>,
    pub(super) place: Place,
    /// The variables of each block, the inner one last.
    blocks: Vec<HashMap<String, Ty>>,
}

impl<'c, 'a> Scope<'c, 'a> {
    pub(super) fn new(code: &'c Code<'a>, place: Place) -> Self {
        Self {
            code,
            place,
            blocks: vec![HashMap::new()],
        }
    }

    pub(super) fn open(&mut self) {
        self.blocks.push(HashMap::new());
    }

    pub(super) fn close(&mut self) {
        self.blocks.pop();
    }

    pub(super) fn bind(&mut self, pattern: &syn::Pat, ty: Ty) {
        let mut names = Bindings(Vec::new());

        names.visit_pat(pattern);

        // `let (order, user) = ...` has more than one type.
        let ty = if names.0.len() > 1 { Ty::Unknown } else { ty };
        let ty = match pattern {
            syn::Pat::Type(typed) => {
                match self
                    .code
                    .type_inside(&typed.ty, self.place.owner, self.place.file)
                {
                    Ty::External => ty,
                    known => known,
                }
            }
            _ => ty,
        };

        if let Some(scope) = self.blocks.last_mut() {
            scope.extend(names.0.into_iter().map(|name| (name, ty)));
        }
    }

    /// Whether a path is a variable, as a closure that the function keeps.
    pub(super) fn has(&self, path: &syn::Path) -> bool {
        path.get_ident()
            .is_some_and(|name| self.variable(&name.to_string()).is_some())
    }

    fn variable(&self, name: &str) -> Option<Ty> {
        let mut scopes = self.blocks.iter().rev();

        scopes.find_map(|scope| scope.get(name).copied())
    }

    /// What an expression gives, when the code around it says so.
    pub(super) fn type_of(&self, expr: &syn::Expr) -> Ty {
        match expr {
            syn::Expr::Await(one) => self.type_of(&one.base),
            syn::Expr::Try(one) => self.type_of(&one.expr),
            syn::Expr::Paren(one) => self.type_of(&one.expr),
            syn::Expr::Reference(one) => self.type_of(&one.expr),
            syn::Expr::Unary(one) => self.type_of(&one.expr),
            syn::Expr::Index(one) => self.type_of(&one.expr),
            syn::Expr::Field(field) => self.type_of_field(field),
            syn::Expr::Path(path) => self.type_of_path(&path.path),
            syn::Expr::Struct(one) => self.type_of_path(&one.path),
            syn::Expr::MethodCall(call) => self.type_of_method(call),
            syn::Expr::Call(call) => self.type_of_call(call),
            syn::Expr::Lit(_) | syn::Expr::Macro(_) | syn::Expr::Binary(_) => Ty::External,
            _ => Ty::Unknown,
        }
    }

    fn type_of_field(&self, field: &syn::ExprField) -> Ty {
        let owner = match self.type_of(&field.base) {
            Ty::Known(owner) => owner,
            other => return other,
        };
        let syn::Member::Named(name) = &field.member else {
            return Ty::Unknown;
        };
        let owner_type = &self.code.types[owner];

        match owner_type.fields.get(&name.to_string()) {
            Some(ty) if mentions(ty, &owner_type.generics) => Ty::Unknown,
            Some(ty) => self.code.type_inside(ty, Some(owner), owner_type.file),
            // `self.logger` of a command.
            None => Ty::External,
        }
    }

    fn type_of_path(&self, path: &syn::Path) -> Ty {
        let Some(last) = path.segments.last() else {
            return Ty::Unknown;
        };
        let name = last.ident.to_string();

        if path.segments.len() == 1 {
            if name == "self" || name == "Self" {
                return self.place.owner.map_or(Ty::External, Ty::Known);
            }

            if let Some(ty) = self.variable(&name) {
                return ty;
            }
        }

        self.code
            .find_type(&name, self.place.file)
            .map_or(Ty::External, Ty::Known)
    }

    fn type_of_call(&self, call: &syn::ExprCall) -> Ty {
        let syn::Expr::Path(path) = &*call.func else {
            return Ty::Unknown;
        };

        if let Some(ty) = self.turbofish(path.path.segments.last().map(|last| &last.arguments)) {
            return ty;
        }

        if let Some(function) = self.function(&path.path) {
            return self.code.returns(function);
        }

        // `Order::default()`, whose function comes from a derive. `Some(order)` and
        // `Arc::new(order)` give the order.
        match (self.owner_of(&path.path), call.args.first()) {
            (Some(owner), _) => Ty::Known(owner),
            (None, Some(value)) if path.path.segments.len() == 1 => self.type_of(value),
            (None, Some(value)) => match self.type_of(value) {
                Ty::Known(owner) => Ty::Known(owner),
                _ => Ty::External,
            },
            _ => Ty::External,
        }
    }

    fn type_of_method(&self, call: &syn::ExprMethodCall) -> Ty {
        let name = call.method.to_string();
        let receiver = self.type_of(&call.receiver);

        if let Some(generics) = &call.turbofish
            && let Some(ty) = self.type_in_generics(generics)
        {
            return ty;
        }

        match receiver {
            Ty::Known(owner) => match self.code.method(owner, &name) {
                Some(function) => self.code.returns(function),
                None if is_in(SAME, &name) => receiver,
                None => Ty::External,
            },
            other => other,
        }
    }

    /// `Orders` in `Ioc::get::<Orders>()`.
    fn turbofish(&self, arguments: Option<&syn::PathArguments>) -> Option<Ty> {
        match arguments {
            Some(syn::PathArguments::AngleBracketed(generics)) => self.type_in_generics(generics),
            _ => None,
        }
    }

    fn type_in_generics(&self, generics: &syn::AngleBracketedGenericArguments) -> Option<Ty> {
        generics.args.iter().find_map(|argument| match argument {
            syn::GenericArgument::Type(ty) => {
                let ty = self.code.type_inside(ty, self.place.owner, self.place.file);

                matches!(ty, Ty::Known(_)).then_some(ty)
            }
            _ => None,
        })
    }

    /// `Order` in `Order::find`.
    pub(super) fn owner_of(&self, path: &syn::Path) -> Option<usize> {
        let owner = path.segments.iter().rev().nth(1)?.ident.to_string();

        match owner.as_str() {
            "Self" => self.place.owner,
            owner => self.code.find_type(owner, self.place.file),
        }
    }

    /// The function of the project that a path names.
    pub(super) fn function(&self, path: &syn::Path) -> Option<usize> {
        let name = path.segments.last()?.ident.to_string();

        if let Some(owner) = self.owner_of(path) {
            return self.code.method(owner, &name);
        }

        let module = path.segments.iter().rev().nth(1);

        if module.is_none() && self.variable(&name).is_some() {
            return None;
        }

        let module = module.map(|module| module.ident.to_string());

        // `Orders::find` of a library is not the function `find` of the project.
        if module
            .as_ref()
            .is_some_and(|module| module.starts_with(char::is_uppercase))
        {
            return None;
        }

        self.code
            .find_function(&name, module.as_deref(), self.place.file)
    }
}

/// The variables that a pattern creates.
struct Bindings(Vec<String>);

impl Visit<'_> for Bindings {
    fn visit_pat_ident(&mut self, pattern: &syn::PatIdent) {
        let name = pattern.ident.to_string();

        // `None` and a constant are not variables.
        if name.starts_with(|char: char| char.is_lowercase() || char == '_') {
            self.0.push(name);
        }

        visit::visit_pat_ident(self, pattern);
    }
}
