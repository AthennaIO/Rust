//! Code that looks ready and is not: what hides an error, a test that proves nothing, and
//! the same function written twice.

use std::collections::{HashMap, HashSet};

use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use super::allow::Allowed;
use super::finding::{Finding, Rule};
use super::functions::{Function, functions};
use super::{Findings, Source};

/// A function with fewer tokens than this may be equal to another one by chance.
const MIN_TOKENS: usize = 60;

pub(super) fn check(source: &Source, findings: &mut Findings) {
    let functions = functions(&source.syntax);
    let helpers = helpers_that_check(&functions);

    for function in functions.iter().filter(|function| function.is_test()) {
        if !checks_something(function, &helpers) {
            let message = format!("`{}` checks nothing", function.name());

            findings.add(Rule::TestWithoutAssert, function.line(), message);
        }
    }

    Slop { source, findings }.visit_file(&source.syntax);
}

/// Whether the test has an assert, or calls something that has one.
fn checks_something(function: &Function<'_>, helpers: &HashSet<String>) -> bool {
    let panics = function
        .attributes
        .iter()
        .any(|attribute| attribute.path().is_ident("should_panic"));

    panics || has_check(function.body.to_token_stream(), helpers)
}

/// The functions of the file that have an assert, or call another one that has.
fn helpers_that_check(functions: &[Function<'_>]) -> HashSet<String> {
    let mut helpers = HashSet::new();

    loop {
        let found: Vec<_> = functions
            .iter()
            .filter(|function| !function.is_test() && !helpers.contains(&function.name()))
            .filter(|function| has_check(function.body.to_token_stream(), &helpers))
            .map(Function::name)
            .collect();

        if found.is_empty() {
            return helpers;
        }

        helpers.extend(found);
    }
}

fn has_check(tokens: TokenStream, helpers: &HashSet<String>) -> bool {
    tokens.into_iter().any(|token| match token {
        TokenTree::Group(group) => has_check(group.stream(), helpers),
        TokenTree::Ident(name) => {
            let name = name.to_string();

            helpers.contains(&name)
                || ["assert", "check", "verify", "panic", "unwrap_err"]
                    .iter()
                    .any(|word| name.contains(word))
        }
        _ => false,
    })
}

struct Slop<'a> {
    source: &'a Source,
    findings: &'a mut Findings,
}

impl Slop<'_> {
    fn ignored(&mut self, line: usize, what: &str) {
        // A reason above it is what the rule asks for.
        if !self.source.in_test(line) && !self.source.has_comment_at(line) {
            self.findings
                .add(Rule::IgnoredError, line, format!("{what} hides an error"));
        }
    }
}

impl<'a> Visit<'a> for Slop<'_> {
    fn visit_stmt(&mut self, statement: &'a syn::Stmt) {
        let line = statement.span().start().line;

        match statement {
            syn::Stmt::Expr(syn::Expr::MethodCall(call), Some(_))
                if call.method == "ok" && call.args.is_empty() =>
            {
                self.ignored(line, "`.ok();`");
            }
            syn::Stmt::Local(local) if matches!(local.pat, syn::Pat::Wild(_)) && calls(local) => {
                self.ignored(line, "`let _ =`");
            }
            _ => {}
        }

        visit::visit_stmt(self, statement);
    }

    fn visit_arm(&mut self, arm: &'a syn::Arm) {
        let is_error =
            matches!(&arm.pat, syn::Pat::TupleStruct(pattern) if pattern.path.is_ident("Err"));
        let is_empty = match &*arm.body {
            syn::Expr::Block(body) => body.block.stmts.is_empty(),
            syn::Expr::Tuple(body) => body.elems.is_empty(),
            _ => false,
        };

        if is_error && is_empty {
            self.ignored(arm.span().start().line, "an empty `Err`");
        }

        visit::visit_arm(self, arm);
    }

    fn visit_macro(&mut self, item: &'a syn::Macro) {
        let line = item.span().start().line;

        if (item.path.is_ident("todo") || item.path.is_ident("unimplemented"))
            && !self.source.in_test(line)
        {
            self.findings.add(
                Rule::UnfinishedCode,
                line,
                "this stops the program when it runs".to_string(),
            );
        }
    }

    fn visit_attribute(&mut self, attribute: &'a syn::Attribute) {
        let line = attribute.span().start().line;
        let name = |name: &str| attribute.path().is_ident(name);

        if name("ignore") && matches!(attribute.meta, syn::Meta::Path(_)) {
            self.findings.add(
                Rule::IgnoredTest,
                line,
                "this test does not run".to_string(),
            );
        }

        let has_reason = attribute.to_token_stream().into_iter().any(has_reason);

        if (name("allow") || name("expect"))
            && !has_reason
            && !self.source.in_test(line)
            && !self.source.has_comment_at(line)
        {
            self.findings.add(
                Rule::AllowWithoutReason,
                line,
                "this turns a rule of Rust off".to_string(),
            );
        }
    }
}

fn has_reason(token: TokenTree) -> bool {
    match token {
        TokenTree::Group(group) => group.stream().into_iter().any(has_reason),
        TokenTree::Ident(name) => name == "reason",
        _ => false,
    }
}

/// Whether the value of the `let` comes from a call, which may fail. `write!` is out: on a
/// `String` it never fails, and a closed terminal has nobody to tell.
fn calls(local: &syn::Local) -> bool {
    let value = local.init.as_ref().map(|init| &*init.expr);

    matches!(
        value,
        Some(syn::Expr::Call(_) | syn::Expr::MethodCall(_) | syn::Expr::Await(_))
    )
}

/// Find the functions with the same body, in the whole project.
pub(super) fn repeated(sources: &[Source]) -> Vec<Finding> {
    let mut first: HashMap<String, (String, String)> = HashMap::new();
    let mut findings = Vec::new();

    for source in sources {
        let allowed = Allowed::of(source);

        for (function, shape) in shapes(source) {
            let name = function.name();

            if let Some((other, place)) = first.get(&shape) {
                let finding = Finding {
                    rule: Rule::RepeatedFunction,
                    file: source.path.clone(),
                    line: function.line(),
                    message: format!("`{name}` is equal to `{other}`, in {place}"),
                };

                findings.extend(Some(finding).filter(|finding| !allowed.has(finding)));
            } else {
                first.insert(
                    shape,
                    (name, format!("{}:{}", source.path, function.line())),
                );
            }
        }
    }

    findings
}

/// The functions of the file that are long enough to compare, without the tests.
fn shapes(source: &Source) -> impl Iterator<Item = (Function<'_>, String)> {
    let functions = functions(&source.syntax).into_iter();

    functions
        .filter(|function| !source.in_test(function.line()))
        .filter_map(|function| {
            let shape = Shape::of(&function);

            (shape.size >= MIN_TOKENS).then_some((function, shape.text))
        })
}

/// The body of a function, where the names of its own variables do not count.
struct Shape {
    text: String,
    size: usize,
    variables: Vec<String>,
}

impl Shape {
    fn of(function: &Function<'_>) -> Self {
        let mut names = Variables::default();

        names.visit_signature(function.signature);
        names.visit_block(function.body);

        let mut shape = Self {
            text: String::new(),
            size: 0,
            variables: names.free(),
        };

        shape.write(function.signature.output.to_token_stream());
        shape.write(function.body.to_token_stream());

        shape
    }

    fn write(&mut self, tokens: TokenStream) {
        let mut after_dot = false;

        for token in tokens {
            self.size += 1;

            if let TokenTree::Group(group) = token {
                self.text.push_str(&format!("{:?}", group.delimiter()));
                self.write(group.stream());
                self.text.push('.');
                after_dot = false;

                continue;
            }

            let text = token.to_string();
            // In `session.old`, `old` is a field, even when a variable has the same name.
            let variable = self
                .variables
                .iter()
                .position(|name| !after_dot && *name == text);

            match variable {
                Some(index) => self.text.push_str(&format!("${index}")),
                None => self.text.push_str(&text),
            }

            self.text.push(' ');
            after_dot = text == ".";
        }
    }
}

/// The variables of a function whose names are free: the ones of `Point { x, y }` are the
/// names of the fields.
#[derive(Default)]
struct Variables {
    names: Vec<String>,
    fields: HashSet<String>,
}

impl Variables {
    fn free(self) -> Vec<String> {
        let names = self.names.into_iter();

        names.filter(|name| !self.fields.contains(name)).collect()
    }
}

impl<'a> Visit<'a> for Variables {
    fn visit_pat_ident(&mut self, pattern: &'a syn::PatIdent) {
        self.names.push(pattern.ident.to_string());
        visit::visit_pat_ident(self, pattern);
    }

    fn visit_field_pat(&mut self, field: &'a syn::FieldPat) {
        if field.colon_token.is_none() {
            self.fields
                .insert(field.member.to_token_stream().to_string());
        }

        visit::visit_field_pat(self, field);
    }

    fn visit_field_value(&mut self, field: &'a syn::FieldValue) {
        if field.colon_token.is_none() {
            self.fields
                .insert(field.member.to_token_stream().to_string());
        }

        visit::visit_field_value(self, field);
    }
}
