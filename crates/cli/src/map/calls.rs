//! What each function does: the functions of the project that it calls, the tables that it
//! reads and changes, and the other services. A call that the code does not prove goes in a
//! list of its own.

use std::collections::BTreeSet;

use quote::ToTokens;
use syn::visit::{self, Visit};

use super::code::{Code, Function, Ty, line, text_of};
use super::links::{Links, Unsure};
use super::sql;
use super::tokens;
use super::types::{Place, Scope, is_in, mentions};

/// Facades whose closures are routes and commands, which `routes` reads.
const ROUTES: [&str; 3] = ["Route", "WebSocket", "Artisan"];
/// The methods of a query that change the table.
const WRITES: &str = "create create_many create_or_first create_or_ignore create_or_update decrement \
    decrement_json delete increment increment_json insert insert_many truncate \
    update update_many upsert";
/// Names that Rust and almost every library have, so they say nothing about the project.
const COMMON: &str = "all and_then any append apply as_str body bool borrow build chain char_indices \
    chars check clear clone close code collect contains count create default delete \
    drain end ends_with entry enumerate eq execute extend filter find finish first \
    flatten flush fmt fold get handle hash header headers id insert into_iter \
    is_empty is_err is_none is_ok is_some iter join json keys kind last len lines \
    load lock map map_err max merge message min name new next ok open or_else parse \
    path pop position post push read remove replace retain rev run save send set \
    skip sort split start starts_with status stop sum swap take text then to_string \
    trim unwrap unwrap_or update value values version wait with write zip";

pub(super) fn of_function(code: &Code, function: &Function) -> Links {
    // The function of the routes only points to what answers them.
    if function.is_routes {
        return Links::default();
    }

    let place = Place {
        file: function.file,
        owner: function.owner,
    };
    let mut walk = Walk::new(code, place);

    let params = function.signature.generics.type_params();
    let mut generics: Vec<String> = params.map(|one| one.ident.to_string()).collect();

    if let Some(owner) = function.owner {
        generics.extend(code.types[owner].generics.iter().cloned());
    }

    for input in &function.signature.inputs {
        if let syn::FnArg::Typed(input) = input {
            let ty = code.type_inside(&input.ty, place.owner, place.file);
            let is_generic = mentions(&input.ty, &generics);
            let ty = if is_generic { Ty::Unknown } else { ty };

            if is_generic
                || mentions(
                    &input.ty,
                    &["Fn", "FnMut", "FnOnce", "fn"].map(String::from),
                )
            {
                let names = input.pat.to_token_stream().to_string();

                walk.received
                    .insert(names.trim_start_matches("mut ").to_string());
            }

            walk.scope.bind(&input.pat, ty);
        }
    }

    walk.visit_block(function.body);
    walk.end()
}

/// What a closure of a route or of a command does.
pub(super) fn of_closure(code: &Code, closure: &syn::Expr, place: Place) -> Links {
    let mut walk = Walk::new(code, place);

    walk.visit_expr(closure);
    walk.end()
}

struct Walk<'c, 'a> {
    code: &'c Code<'a>,
    scope: Scope<'c, 'a>,
    links: Links,
    has_client: bool,
    has_client_at: usize,
    has_address: bool,
    /// The parameters that may be a function.
    received: BTreeSet<String>,
}

impl<'c, 'a> Walk<'c, 'a> {
    fn new(code: &'c Code<'a>, place: Place) -> Self {
        Self {
            code,
            scope: Scope::new(code, place),
            links: Links::default(),
            has_client: false,
            has_client_at: 0,
            has_address: false,
            received: BTreeSet::new(),
        }
    }

    fn end(mut self) -> Links {
        if !self.has_client {
            // An address without a client is a link, or a text.
            self.links.hosts.clear();
        } else if !self.has_address {
            let address = "(an address that the code builds)";

            self.links.hosts.insert(address.to_string());
            self.links
                .unsure
                .insert(Unsure::new(self.has_client_at, address));
        }

        self.links
    }

    fn call(&mut self, function: usize) {
        if !self.links.calls.contains(&function) {
            self.links.calls.push(function);
        }
    }

    fn scoped(&mut self, work: impl FnOnce(&mut Self)) {
        self.scope.open();
        work(self);
        self.scope.close();
    }

    /// Link `receiver.method()`, or say what it may be.
    fn link_method(&mut self, call: &syn::ExprMethodCall) {
        let name = call.method.to_string();

        match self.scope.type_of(&call.receiver) {
            // A trait says what exists, and not which one runs.
            Ty::Known(owner) if self.code.types[owner].is_trait => self.doubt(call, &name),
            Ty::Known(owner) => match self.code.method(owner, &name) {
                Some(function) => self.call(function),
                // `Deref` gives the functions of another type.
                None if self.code.types[owner].has_deref || !is_in(COMMON, &name) => {
                    self.doubt(call, &name);
                }
                None => {}
            },
            Ty::Unknown => self.doubt(call, &name),
            // A type of a library may still give one of the project.
            Ty::External if !is_in(COMMON, &name) => self.doubt(call, &name),
            Ty::External => {}
        }
    }

    fn doubt(&mut self, call: &syn::ExprMethodCall, name: &str) {
        let maybe = self.code.methods(name).to_vec();

        if !maybe.is_empty() {
            self.links.unsure.insert(Unsure {
                line: line(&call.method),
                what: format!("{name}()"),
                maybe,
                is_common: is_in(COMMON, name),
            });
        }
    }

    /// A call of a function without a type, that `Scope::function` did not find.
    fn doubt_function(&mut self, call: &syn::ExprCall, path: &syn::Path) {
        let Some(name) = path.segments.last().map(|last| last.ident.to_string()) else {
            return;
        };
        let line = line(&call.func);

        if path.get_ident().is_some() && self.received.contains(&name) {
            self.links.unsure.insert(Unsure::new(
                line,
                &format!("{name}(), a function that it receives,"),
            ));
            return;
        }

        // `Payment::charge(&card)`, where `Payment` is a trait.
        if let Some(owner) = self.scope.owner_of(path) {
            let maybe = self.code.methods(&name);

            if self.code.types[owner].is_trait && self.scope.function(path).is_none() {
                self.links.unsure.insert(Unsure {
                    line,
                    what: format!("{name}()"),
                    maybe: maybe.to_vec(),
                    is_common: false,
                });
            }

            return;
        }

        let is_known = self.scope.function(path).is_some() || self.scope.has(path);
        let maybe = self.code.named(&name, self.scope.place.file);

        if !is_known && !maybe.is_empty() {
            self.links.unsure.insert(Unsure {
                line,
                what: format!("{name}()"),
                maybe: maybe.to_vec(),
                is_common: is_in(COMMON, &name),
            });
        }
    }

    fn add_text(&mut self, text: &str) {
        for (table, writes) in sql::tables(text) {
            *self.links.tables.entry(table).or_default() |= writes;
        }

        for start in ["https://", "http://", "wss://", "ws://"] {
            let Some((_, rest)) = text.split_once(start) else {
                continue;
            };
            let host = rest.split(['/', '?', '{', ' ', '"']).next().unwrap_or(rest);

            if !host.is_empty() {
                self.links.hosts.insert(host.to_string());
                self.has_address = true;
            }
        }
    }

    fn add_call(&mut self, call: &syn::ExprCall, path: &syn::Path) {
        let names: Vec<String> = path
            .segments
            .iter()
            .map(|part| part.ident.to_string())
            .collect();
        let text = call.args.first().and_then(|one| self.text(one));

        match (
            names.iter().map(String::as_str).collect::<Vec<_>>()[..].last_chunk(),
            text,
        ) {
            (Some(["Database", "table"]), Some(table)) => {
                self.links.tables.entry(table).or_default();
            }
            (Some(["Artisan", "call"]), Some(command)) => {
                let name = command.split_whitespace().next().unwrap_or_default();

                self.links.commands.insert(name.to_string());
            }
            (Some(["HttpClient" | "WebSocket", _]), _) => {
                self.has_client = true;
                self.has_client_at = line(&call.func);
            }
            (Some(["Database", "table"]), None) => {
                self.built(call, "the table of Database::table()")
            }
            (Some(["Database", "raw"]), None) => self.built(call, "the SQL of Database::raw()"),
            (Some(["Artisan", "call"]), None) => self.built(call, "the command of Artisan::call()"),
            _ => {}
        }
    }

    fn built(&mut self, call: &syn::ExprCall, what: &str) {
        self.links
            .unsure
            .insert(Unsure::new(line(&call.func), what));
    }

    /// The text of an expression, which may be in a constant.
    fn text(&self, expr: &syn::Expr) -> Option<String> {
        let syn::Expr::Path(path) = expr else {
            return text_of(expr);
        };
        let constants = &self.code.files[self.scope.place.file].constants;

        constants.get(&path.path.get_ident()?.to_string()).cloned()
    }
}

/// The first expression of `Database::table("orders").filter(...)`.
pub(super) fn root(expr: &syn::Expr) -> &syn::Expr {
    match expr {
        syn::Expr::MethodCall(call) => root(&call.receiver),
        syn::Expr::Await(one) => root(&one.base),
        syn::Expr::Try(one) => root(&one.expr),
        other => other,
    }
}

/// Whether it starts with `Route::get(...)`, or another that creates a route or a command.
pub(super) fn is_route(expr: &syn::Expr) -> bool {
    let syn::Expr::Call(call) = root(expr) else {
        return false;
    };
    let syn::Expr::Path(path) = &*call.func else {
        return false;
    };
    let mut names = path
        .path
        .segments
        .iter()
        .rev()
        .map(|one| one.ident.to_string());
    let (name, owner) = (names.next(), names.next());

    match (owner.as_deref(), name.as_deref()) {
        (Some("Route"), _) => true,
        (Some(owner), Some("route")) => ROUTES.contains(&owner),
        _ => false,
    }
}

impl Visit<'_> for Walk<'_, '_> {
    fn visit_block(&mut self, block: &syn::Block) {
        self.scoped(|walk| visit::visit_block(walk, block));
    }

    fn visit_local(&mut self, local: &syn::Local) {
        let mut ty = Ty::Unknown;

        if let Some(init) = &local.init {
            self.visit_expr(&init.expr);
            ty = self.scope.type_of(&init.expr);

            if let Some((_, other)) = &init.diverge {
                self.visit_expr(other);
            }
        }

        self.scope.bind(&local.pat, ty);
    }

    fn visit_expr_let(&mut self, one: &syn::ExprLet) {
        self.visit_expr(&one.expr);

        let ty = self.scope.type_of(&one.expr);

        self.scope.bind(&one.pat, ty);
    }

    fn visit_expr_for_loop(&mut self, one: &syn::ExprForLoop) {
        self.visit_expr(&one.expr);

        let ty = self.scope.type_of(&one.expr);

        self.scoped(|walk| {
            walk.scope.bind(&one.pat, ty);
            walk.visit_block(&one.body);
        });
    }

    fn visit_expr_match(&mut self, one: &syn::ExprMatch) {
        self.visit_expr(&one.expr);

        let ty = self.scope.type_of(&one.expr);

        for arm in &one.arms {
            self.scoped(|walk| {
                walk.scope.bind(&arm.pat, ty);
                visit::visit_arm(walk, arm);
            });
        }
    }

    fn visit_expr_closure(&mut self, one: &syn::ExprClosure) {
        self.scoped(|walk| {
            for input in &one.inputs {
                walk.scope.bind(input, Ty::Unknown);
            }

            walk.visit_expr(&one.body);
        });
    }

    fn visit_expr_method_call(&mut self, call: &syn::ExprMethodCall) {
        if is_route(&call.receiver) {
            return;
        }

        self.visit_expr(&call.receiver);
        self.link_method(call);

        let name = call.method.to_string();

        if let syn::Expr::Call(first) = root(&call.receiver)
            && is_table(first)
            && let Some(table) = first.args.first().and_then(|one| self.text(one))
            && is_in(WRITES, &name)
        {
            self.links.tables.insert(table, true);
        }

        if name.ends_with("join")
            && matches!(root(&call.receiver), syn::Expr::Call(first) if is_table(first))
            && let Some(table) = call.args.first().and_then(|one| self.text(one))
        {
            self.links.tables.entry(table).or_default();
        }

        for argument in &call.args {
            self.visit_expr(argument);
        }
    }

    fn visit_expr_call(&mut self, call: &syn::ExprCall) {
        if let syn::Expr::Path(path) = &*call.func {
            let is_route = path.path.segments.len() > 1 && is_route(&syn::Expr::Call(call.clone()));

            if is_route {
                return;
            }

            self.add_call(call, &path.path);
            self.doubt_function(call, &path.path);
        } else if let syn::Expr::Paren(field) = &*call.func
            && matches!(&*field.expr, syn::Expr::Field(_))
        {
            let name = field.to_token_stream().to_string().replace(' ', "");
            let what = format!("{name}(), a function that the value keeps,");

            self.links
                .unsure
                .insert(Unsure::new(line(&call.func), &what));
        }

        visit::visit_expr_call(self, call);
    }

    fn visit_expr_path(&mut self, path: &syn::ExprPath) {
        if let Some(function) = self.scope.function(&path.path) {
            self.call(function);
        }

        // `Database::raw(QUERY)`, with the text in a constant.
        let text = path.path.get_ident().and_then(|name| {
            let constants = &self.code.files[self.scope.place.file].constants;

            constants.get(&name.to_string()).cloned()
        });

        if let Some(text) = text {
            self.add_text(&text);
        }
    }

    fn visit_lit_str(&mut self, text: &syn::LitStr) {
        self.add_text(&text.value());
    }

    fn visit_macro(&mut self, one: &syn::Macro) {
        let name = one.path.segments.last().map(|last| last.ident.to_string());

        if let Some(name) = name.filter(|name| self.code.macros.contains(name)) {
            let what = format!("the code that {name}!() writes");

            self.links
                .unsure
                .insert(Unsure::new(line(&one.path), &what));
        }

        for expr in tokens::expressions(one.tokens.clone()) {
            self.visit_expr(&expr);
        }
    }
}

fn is_table(call: &syn::ExprCall) -> bool {
    matches!(&*call.func, syn::Expr::Path(path)
        if path.path.segments.last().is_some_and(|last| last.ident == "table"))
}
