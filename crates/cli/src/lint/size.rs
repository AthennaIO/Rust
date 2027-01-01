//! Files, functions and levels that a person can hold in the head.

use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use super::finding::Rule;
use super::functions::{Function, functions};
use super::{Findings, Settings, Source};

pub(super) fn check(source: &Source, settings: &Settings, findings: &mut Findings) {
    let size = source.size();

    if !source.is_test() && size > settings.file_lines {
        let message = format!(
            "{size} lines of code, and the limit is {}",
            settings.file_lines
        );

        findings.add(Rule::FileTooLong, 1, message);
    }

    for function in functions(&source.syntax) {
        check_function(source, settings, &function, findings);
    }
}

fn check_function(
    source: &Source,
    settings: &Settings,
    function: &Function<'_>,
    findings: &mut Findings,
) {
    let name = function.name();
    let braces = function.body.brace_token.span;
    let lines = source.code_lines(braces.open().start().line + 1..braces.close().start().line);

    let mut levels = Levels::default();

    levels.visit_block(function.body);

    if lines > settings.function_lines {
        let limit = settings.function_lines;
        let message = format!("`{name}` has {lines} lines of code, and the limit is {limit}");

        findings.add(Rule::FunctionTooLong, function.line(), message);
    } else if lines > settings.busy_lines && levels.decisions > settings.busy_decisions {
        let decisions = levels.decisions;
        let message = format!("`{name}` has {lines} lines of code and {decisions} decisions");

        findings.add(Rule::BusyFunction, function.line(), message);
    }

    let arguments = function.signature.inputs.iter();
    let arguments = arguments
        .filter(|input| matches!(input, syn::FnArg::Typed(_)))
        .count();

    if arguments > settings.arguments {
        let message = format!(
            "`{name}` has {arguments} arguments, and the limit is {}",
            settings.arguments
        );

        findings.add(Rule::TooManyArguments, function.line(), message);
    }

    if levels.deepest > settings.nesting {
        let message = format!(
            "`{name}` has {} levels, and the limit is {}",
            levels.deepest, settings.nesting
        );

        findings.add(Rule::NestedTooDeep, levels.line, message);
    }
}

/// Counts the `if`, `match` and loops that are inside others.
#[derive(Default)]
struct Levels {
    /// Each `if`, `match` and loop. A `match` is one, as a table with many lines is.
    decisions: usize,
    now: usize,
    deepest: usize,
    line: usize,
}

impl Levels {
    /// Go into something that decides what runs.
    fn enter(&mut self, line: usize, inside: impl FnOnce(&mut Self)) {
        self.decisions += 1;
        self.deeper(line, inside);
    }

    fn deeper(&mut self, line: usize, inside: impl FnOnce(&mut Self)) {
        self.now += 1;

        if self.now > self.deepest {
            self.deepest = self.now;
            self.line = line;
        }

        inside(self);
        self.now -= 1;
    }
}

impl<'a> Visit<'a> for Levels {
    fn visit_expr_if(&mut self, item: &'a syn::ExprIf) {
        self.enter(item.span().start().line, |levels| {
            levels.visit_expr(&item.cond);
            levels.visit_block(&item.then_branch);
        });

        // An `else if` is at the level of its `if`.
        match &item.else_branch {
            Some((_, branch)) if matches!(**branch, syn::Expr::If(_)) => self.visit_expr(branch),
            Some((_, branch)) => {
                self.deeper(item.span().start().line, |levels| levels.visit_expr(branch))
            }
            None => {}
        }
    }

    fn visit_expr_match(&mut self, item: &'a syn::ExprMatch) {
        self.enter(item.span().start().line, |levels| {
            visit::visit_expr_match(levels, item)
        });
    }

    fn visit_expr_for_loop(&mut self, item: &'a syn::ExprForLoop) {
        self.enter(item.span().start().line, |levels| {
            visit::visit_expr_for_loop(levels, item)
        });
    }

    fn visit_expr_while(&mut self, item: &'a syn::ExprWhile) {
        self.enter(item.span().start().line, |levels| {
            visit::visit_expr_while(levels, item)
        });
    }

    fn visit_expr_loop(&mut self, item: &'a syn::ExprLoop) {
        self.enter(item.span().start().line, |levels| {
            visit::visit_expr_loop(levels, item)
        });
    }

    // A function inside another one is checked alone.
    fn visit_item_fn(&mut self, _: &'a syn::ItemFn) {}
}
