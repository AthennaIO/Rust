//! Each thing in its place, in the layout of a project of Athenna.

use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use super::finding::Rule;
use super::{Findings, Source};

/// Names that say nothing, so everything ends up inside.
const CATCH_ALL: [&str; 7] = [
    "util", "utils", "helper", "helpers", "common", "misc", "shared",
];

pub(super) fn check(source: &Source, findings: &mut Findings) {
    if source.is_test() {
        return;
    }

    let parts: Vec<&str> = source.path.trim_end_matches(".rs").split('/').collect();
    let inside = parts
        .iter()
        .position(|part| *part == "src")
        .map_or(&parts[..0], |index| &parts[index + 1..]);

    if let Some(name) = inside.iter().find(|part| CATCH_ALL.contains(part)) {
        findings.add(
            Rule::CatchAllFile,
            1,
            format!("`{name}` does not say what is inside"),
        );
    }

    let mut calls = Calls {
        reads_env: !matches!(inside, ["config", ..] | ["main"] | []),
        controllers: controllers(&source.syntax),
        is_controller: inside.contains(&"controllers"),
        source,
        findings,
    };

    calls.visit_file(&source.syntax);
}

struct Calls<'a> {
    reads_env: bool,
    /// The structs with `#[controller]`, or `#[mcp_controller]`.
    controllers: Vec<&'a syn::Ident>,
    is_controller: bool,
    source: &'a Source,
    findings: &'a mut Findings,
}

/// A project chooses its folders, so a controller is also known by its attribute.
fn controllers(syntax: &syn::File) -> Vec<&syn::Ident> {
    syntax
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Struct(item) if item.attrs.iter().any(is_controller) => Some(&item.ident),
            _ => None,
        })
        .collect()
}

fn is_controller(attribute: &syn::Attribute) -> bool {
    attribute
        .path()
        .segments
        .last()
        .is_some_and(|name| name.ident == "controller" || name.ident == "mcp_controller")
}

impl<'a> Visit<'a> for Calls<'a> {
    fn visit_item_impl(&mut self, item: &'a syn::ItemImpl) {
        let before = self.is_controller;

        if let syn::Type::Path(of) = &*item.self_ty {
            self.is_controller |= self.controllers.iter().any(|name| of.path.is_ident(*name));
        }

        visit::visit_item_impl(self, item);
        self.is_controller = before;
    }

    fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
        let line = call.span().start().line;

        if let syn::Expr::Path(function) = &*call.func
            && !self.source.in_test(line)
        {
            let path: Vec<String> = function
                .path
                .segments
                .iter()
                .map(|part| part.ident.to_string())
                .collect();
            let path: Vec<&str> = path.iter().map(String::as_str).collect();

            if self.reads_env && matches!(path[..], [.., "env", "var" | "var_os"]) {
                self.findings.add(
                    Rule::EnvOutsideConfig,
                    line,
                    "this reads a variable of the environment".into(),
                );
            }

            if self.is_controller && matches!(path[..], [.., "Database" | "HttpClient", _]) {
                let message = format!("the controller calls `{}`", path.join("::"));

                self.findings.add(Rule::QueryInController, line, message);
            }
        }

        visit::visit_expr_call(self, call);
    }
}
