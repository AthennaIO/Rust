//! The middlewares of every request, which no route names: the ones of `Server::middleware()`
//! and the structs with `global`.

use syn::visit::{self, Visit};

use super::calls;
use super::code::{Code, Kind, line, text_of};
use super::links::Links;
use super::types::Place;

/// The functions of a middleware, one of each kind.
const RUNS: [&str; 3] = ["handle", "intercept", "terminate"];

pub(super) struct Global {
    pub(super) name: String,
    pub(super) links: Links,
}

pub(super) fn read(code: &Code) -> Vec<Global> {
    let mut found = Vec::new();

    for function in &code.functions {
        let place = Place {
            file: function.file,
            owner: function.owner,
        };

        Reader {
            code,
            place,
            found: &mut found,
        }
        .visit_block(function.body);
    }

    let types = code
        .types
        .iter()
        .enumerate()
        .filter(|(_, one)| one.is_global);

    found.extend(types.map(|(index, one)| Global {
        name: one.name.clone(),
        links: of_type(code, index),
    }));
    found
}

/// The function of a middleware that runs.
pub(super) fn handler(code: &Code, owner: usize) -> Option<usize> {
    RUNS.iter().find_map(|name| code.method(owner, name))
}

fn of_type(code: &Code, owner: usize) -> Links {
    Links {
        calls: handler(code, owner).into_iter().collect(),
        ..Links::default()
    }
}

struct Reader<'c, 'a> {
    code: &'c Code<'a>,
    place: Place,
    found: &'c mut Vec<Global>,
}

impl Visit<'_> for Reader<'_, '_> {
    fn visit_expr_call(&mut self, call: &syn::ExprCall) {
        visit::visit_expr_call(self, call);

        let syn::Expr::Path(path) = &*call.func else {
            return;
        };
        let names: Vec<String> = path
            .path
            .segments
            .iter()
            .map(|one| one.ident.to_string())
            .collect();
        let is_server = match names.as_slice() {
            [.., owner, name] => {
                owner == "Server"
                    && ["middleware", "intercept", "terminate"].contains(&name.as_str())
            }
            _ => false,
        };
        let Some(given) = call.args.first().filter(|_| is_server) else {
            return;
        };

        self.found.push(self.global(given));
    }
}

impl Reader<'_, '_> {
    fn global(&self, given: &syn::Expr) -> Global {
        let at = || format!("{}:{}", self.code.path(self.place.file), line(given));
        // `StartSession`, `StartSession::new()` and `"session"`.
        let name = match given {
            syn::Expr::Closure(_) => format!("closure {}", at()),
            syn::Expr::Path(path) => path
                .path
                .segments
                .last()
                .map_or_else(at, |one| one.ident.to_string()),
            syn::Expr::Struct(one) => one
                .path
                .segments
                .last()
                .map_or_else(at, |one| one.ident.to_string()),
            syn::Expr::Call(call) => match &*call.func {
                syn::Expr::Path(path) => {
                    let parts = path.path.segments.iter().map(|one| one.ident.to_string());
                    let parts: Vec<String> = parts.collect();

                    match parts.as_slice() {
                        [.., owner, _] => owner.clone(),
                        parts => parts.concat(),
                    }
                }
                _ => at(),
            },
            given => text_of(given).unwrap_or_else(at),
        };
        let owner = self.code.types.iter().position(|one| {
            one.kind == Kind::Middleware && (one.alias.as_ref() == Some(&name) || one.name == name)
        });
        let owner = owner.or_else(|| self.code.find_type(&name, self.place.file));
        let links = match owner {
            Some(owner) => of_type(self.code, owner),
            None => calls::of_closure(self.code, given, self.place),
        };

        Global { name, links }
    }
}
