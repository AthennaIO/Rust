//! The routes and the small commands, read from `Route::get()`, `Route::group()` and the
//! others, with the prefixes and the middlewares of the groups around them.

use std::collections::HashSet;

use athenna_common::prelude::*;
use syn::visit::{self, Visit};

use super::calls::{self, is_route};
use super::code::{Code, line, text_of};
use super::links::Links;
use super::types::Place;

const BUILT: &str = "{?}";
/// The actions of `Route::resource()`, with the end of their paths.
const ACTIONS: [(&str, &str, &str); 5] = [
    ("index", "GET", ""),
    ("store", "POST", ""),
    ("show", "GET", "/:id"),
    ("update", "PUT", "/:id"),
    ("delete", "DELETE", "/:id"),
];

#[derive(Debug, Clone)]
pub(super) struct Route {
    /// `GET`, `WS` for a WebSocket, or `COMMAND` for `Artisan::route()`.
    pub(super) method: String,
    pub(super) path: String,
    pub(super) handler: String,
    /// In the order that they run.
    pub(super) middlewares: Vec<String>,
    pub(super) file: usize,
    pub(super) line: usize,
    pub(super) links: Links,
}

impl Route {
    /// The path, or a part of it, comes from a variable.
    pub(super) fn is_built(&self) -> bool {
        self.path.contains('{') && !self.path.ends_with("{fallback}")
    }
}

/// What the groups around a route give to it.
#[derive(Clone, Default)]
struct Group {
    prefix: String,
    middlewares: Vec<String>,
}

pub(super) fn read(code: &Code) -> Vec<Route> {
    let mut routes = Vec::new();
    let mut seen = HashSet::new();
    let all = code.functions.iter().enumerate();
    let (first, others): (Vec<_>, Vec<_>) = all.partition(|(_, function)| function.is_routes);

    // A function that another one calls inside a group is read there, with its prefix.
    for (index, function) in first.into_iter().chain(others) {
        if !seen.contains(&index) {
            let mut reader = Reader {
                code,
                place: Place {
                    file: function.file,
                    owner: function.owner,
                },
                group: Group::default(),
                seen: &mut seen,
                routes: &mut routes,
                is_inside: function.is_routes,
            };

            reader.visit_block(function.body);
        }
    }

    routes
}

struct Reader<'c, 'a> {
    code: &'c Code<'a>,
    place: Place,
    group: Group,
    /// The functions already read, which also stops a function that calls itself.
    seen: &'c mut HashSet<usize>,
    routes: &'c mut Vec<Route>,
    /// Inside what creates routes, so the functions that it calls may create them too.
    is_inside: bool,
}

/// `Route::get("/orders", ...)` and the options after it.
struct Chain<'e> {
    owner: String,
    name: String,
    call: &'e syn::ExprCall,
    options: Vec<(String, &'e syn::ExprMethodCall)>,
}

impl<'e> Chain<'e> {
    fn read(mut expr: &'e syn::Expr) -> Option<Self> {
        let mut options = Vec::new();

        while let syn::Expr::MethodCall(call) = expr {
            options.push((call.method.to_string(), call));
            expr = &call.receiver;
        }

        options.reverse();

        let syn::Expr::Call(call) = expr else {
            return None;
        };
        let syn::Expr::Path(path) = &*call.func else {
            return None;
        };
        let mut names = path.path.segments.iter().rev();
        let name = names.next()?.ident.to_string();
        let owner = names.next()?.ident.to_string();

        Some(Self {
            owner,
            name,
            call,
            options,
        })
    }

    fn texts(&self, name: &str) -> Vec<String> {
        let options = self.options.iter().filter(|(option, _)| option == name);

        options
            .filter_map(|(_, call)| call.args.first().map(path_text))
            .collect()
    }

    /// The names of `RouteResourceType::Index` in `.only([...])`, as `index`.
    fn actions(&self, name: &str) -> Option<Vec<String>> {
        let (_, call) = self.options.iter().find(|(option, _)| option == name)?;
        let Some(syn::Expr::Array(list)) = call.args.first() else {
            return None;
        };

        Some(
            list.elems
                .iter()
                .map(|one| last_of(one).to_lowercase())
                .collect(),
        )
    }
}

impl Reader<'_, '_> {
    fn chain(&mut self, chain: &Chain) {
        let group = Group {
            prefix: join(&self.group.prefix, &chain.texts("prefix").concat()),
            middlewares: self.group.middlewares.clone(),
        };
        let mut group = group;

        for (option, call) in &chain.options {
            if ["middleware", "interceptor", "terminator"].contains(&option.as_str()) {
                group.middlewares.extend(call.args.iter().map(name_of));
            }
        }

        let path = chain.call.args.first().map(path_text).unwrap_or_default();
        let verb = chain.name.to_uppercase();

        match (chain.owner.as_str(), chain.name.as_str()) {
            ("Artisan", "route") => self.add(chain, "COMMAND", path, Group::default()),
            ("WebSocket", "route") => self.add(chain, "WS", join(&group.prefix, &path), group),
            (_, "get" | "post" | "put" | "patch" | "delete" | "options" | "head" | "any") => {
                self.add(chain, &verb, join(&group.prefix, &path), group);
            }
            (_, "redirect" | "view") => {
                self.add(chain, "GET", join(&group.prefix, &path), group);
            }
            (_, "route") => {
                let methods = chain.call.args.get(1).map(methods).unwrap_or_default();

                self.add(chain, &methods, join(&group.prefix, &path), group);
            }
            (_, "fallback") => {
                let path = join(&group.prefix, "{fallback}");

                self.add(chain, "GET", path, group);
            }
            (_, "resource") => self.resource(chain, &path, &group),
            (_, "group") => self.group(chain, group),
            _ => {}
        }
    }

    fn add(&mut self, chain: &Chain, method: &str, path: String, group: Group) {
        let handler = chain.call.args.last();
        let is_closure = matches!(handler, Some(syn::Expr::Closure(_)));
        let links = handler.map(|handler| calls::of_closure(self.code, handler, self.place));
        let handler = match (chain.name.as_str(), handler) {
            ("redirect" | "view", _) => format!("Route::{}", chain.name),
            (_, Some(handler)) if !is_closure => handler_name(handler),
            _ => "closure".to_string(),
        };

        self.routes.push(Route {
            method: method.to_string(),
            path,
            handler,
            middlewares: group.middlewares,
            file: self.place.file,
            line: line(&chain.call.func),
            links: links.unwrap_or_default(),
        });
    }

    fn resource(&mut self, chain: &Chain, path: &str, group: &Group) {
        let syn::Expr::Path(function) = &*chain.call.func else {
            return;
        };
        let controller = function.path.segments.last().and_then(|last| {
            let syn::PathArguments::AngleBracketed(generics) = &last.arguments else {
                return None;
            };
            let syn::GenericArgument::Type(syn::Type::Path(path)) = generics.args.first()? else {
                return None;
            };
            let name = path.path.segments.last()?.ident.to_string();

            self.code.find_type(&name, self.place.file)
        });
        let Some(controller) = controller.map(|index| &self.code.types[index]) else {
            return;
        };
        let mut parts: Vec<&str> = path.trim_matches('/').split('.').collect();
        let main = parts.pop().unwrap_or_default();
        let parents = parts.iter().map(|part| {
            let name = Str::to_snake_case(&Str::singularize(part));

            format!("/{part}/:{name}_id")
        });
        let base = format!("{}/{main}", parents.collect::<String>());
        let (only, except) = (chain.actions("only"), chain.actions("except"));

        for (action, method, end) in ACTIONS {
            let Some(function) = controller.functions.get(action) else {
                continue;
            };
            let is_in = |list: &Vec<String>| list.iter().any(|one| one == action);

            if only.as_ref().is_some_and(|list| !is_in(list)) || except.as_ref().is_some_and(is_in)
            {
                continue;
            }

            self.routes.push(Route {
                method: method.to_string(),
                path: join(&group.prefix, &format!("{base}{end}")),
                handler: self.code.name(*function),
                middlewares: group.middlewares.clone(),
                file: self.place.file,
                line: line(&chain.call.func),
                links: Links {
                    calls: vec![*function],
                    ..Links::default()
                },
            });
        }
    }

    fn group(&mut self, chain: &Chain, group: Group) {
        let outer = std::mem::replace(&mut self.group, group);
        let was_inside = std::mem::replace(&mut self.is_inside, true);

        match chain.call.args.first() {
            Some(syn::Expr::Closure(closure)) => self.visit_expr(&closure.body),
            // `Route::group(admin_routes)`.
            Some(syn::Expr::Path(path)) => self.enter(&path.path),
            _ => {}
        }

        self.group = outer;
        self.is_inside = was_inside;
    }

    /// Read a function of the project, with the groups of who calls it.
    fn enter(&mut self, path: &syn::Path) {
        let mut names = path.segments.iter().rev().map(|one| one.ident.to_string());
        let (Some(name), module) = (names.next(), names.next()) else {
            return;
        };
        let found = self
            .code
            .find_function(&name, module.as_deref(), self.place.file);

        if let Some(index) = found
            && self.seen.insert(index)
        {
            let function = &self.code.functions[index];
            let place = Place {
                file: function.file,
                owner: function.owner,
            };
            let outer = std::mem::replace(&mut self.place, place);

            self.visit_block(function.body);
            self.place = outer;
        }
    }
}

impl Visit<'_> for Reader<'_, '_> {
    fn visit_expr(&mut self, expr: &syn::Expr) {
        if matches!(expr, syn::Expr::MethodCall(_) | syn::Expr::Call(_)) && is_route(expr) {
            if let Some(chain) = Chain::read(expr) {
                self.chain(&chain);
            }

            return;
        }

        if let syn::Expr::Call(call) = expr
            && let syn::Expr::Path(path) = &*call.func
            && self.is_inside
        {
            self.enter(&path.path);
        }

        visit::visit_expr(self, expr);
    }
}

/// Joins as the router does: `/v1` and `/` give `/v1`.
pub(super) fn join(prefix: &str, path: &str) -> String {
    let parts = [prefix, path].map(|part| part.trim_matches('/').to_string());
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();

    format!("/{}", parts.join("/"))
}

/// The text of a path. What a variable gives shows as `{name}`.
fn path_text(expr: &syn::Expr) -> String {
    if let Some(text) = text_of(expr) {
        return text;
    }

    match expr {
        syn::Expr::Reference(one) => path_text(&one.expr),
        syn::Expr::Macro(one) => {
            let text = one.mac.tokens.clone().into_iter().next();
            let text = text.and_then(|text| syn::parse2::<syn::LitStr>(text.into()).ok());

            text.map_or_else(|| BUILT.to_string(), |text| text.value())
        }
        syn::Expr::Path(path) => match path.path.segments.last() {
            Some(last) => format!("{{{}}}", last.ident),
            None => BUILT.to_string(),
        },
        _ => BUILT.to_string(),
    }
}

/// `auth` in `.middleware("auth")`, and `authenticate` in `.middleware(authenticate)`.
fn name_of(expr: &syn::Expr) -> String {
    match (text_of(expr), expr) {
        (Some(text), _) => text,
        (None, syn::Expr::Closure(_)) => "closure".to_string(),
        (None, expr) => last_of(expr),
    }
}

fn last_of(expr: &syn::Expr) -> String {
    match expr {
        syn::Expr::Path(path) => path
            .path
            .segments
            .last()
            .map(|last| last.ident.to_string())
            .unwrap_or_default(),
        syn::Expr::Call(call) => last_of(&call.func),
        syn::Expr::MethodCall(call) => last_of(calls::root(&call.receiver)),
        _ => "(built in the code)".to_string(),
    }
}

/// `OrderController::show`.
fn handler_name(expr: &syn::Expr) -> String {
    let syn::Expr::Path(path) = expr else {
        return "(built in the code)".to_string();
    };
    let names: Vec<String> = path
        .path
        .segments
        .iter()
        .map(|one| one.ident.to_string())
        .collect();

    names[names.len().saturating_sub(2)..].join("::")
}

/// `GET, POST` in `[Method::GET, Method::POST]`.
fn methods(expr: &syn::Expr) -> String {
    match expr {
        syn::Expr::Array(list) => {
            let names: Vec<String> = list.elems.iter().map(last_of).collect();

            names.join(", ")
        }
        syn::Expr::Reference(one) => methods(&one.expr),
        _ => BUILT.to_string(),
    }
}
