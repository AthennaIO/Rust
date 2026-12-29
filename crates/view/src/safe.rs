//! Templates written by the users of an application, as a message a company edits in a
//! panel: read with only the tags and the expressions of a list, and rendered with only
//! their data, within limits.
//!
//! The list is the one of `View.renderSafe()` of the Node.js version, so a template is read
//! the same in both. Two gates keep it: [`compile`] refuses what is not in the list before
//! the render, and the evaluator refuses it again while it runs, as a mistake in one gate
//! must not open the other. Never add to the list something that takes a function, that
//! writes or that gives a function back.

use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use serde_json::Value as Json;

use crate::engine::ast::{Binary, Expr, Item, Key, Operator, Pattern, Step, Unary};
use crate::engine::eval::{Budget, Globals};
use crate::engine::number::is_js_space;
use crate::engine::value::{Collector, TOO_LONG_TEXT, TOO_MANY_STEPS, Value, utf16_len};
use crate::error::{SafeTemplateReason, ViewError};
use crate::tag::{TagSet, built_in};
use crate::template::{
    Node, PartialError, Partials, Template, TemplateError, compile_with, render,
};
use crate::view::state;
use crate::wait::Wait;

/// The characters of a template, counted as JavaScript does.
pub(crate) const MAX_TEMPLATE: usize = 100_000;

/// The characters a render writes, counted as JavaScript does.
pub(crate) const MAX_OUTPUT: usize = 100_000;

/// What a render may do: each expression is one step, and the texts and the items an
/// operation goes through count too.
pub(crate) const MAX_STEPS: u64 = 1_000_000;

/// The longest text an expression may make on the way, in bytes. What a render writes
/// stops much before, at [`MAX_OUTPUT`].
pub(crate) const MAX_TEXT: usize = 4 << 20;

/// The tags. Any other is refused.
const TAGS: [&str; 5] = ["if", "unless", "each", "elseif", "else"];

/// The tags of Edge that this version does not have, refused by their name as the others.
const DROPPED_TAGS: [&str; 1] = ["debugger"];

/// The methods of a text. They only read: none of them takes a function, writes, or makes
/// something of a size the template chooses, as `repeat()` and `padStart()` do.
const TEXT_METHODS: [&str; 9] = [
    "toUpperCase",
    "toLowerCase",
    "trim",
    "includes",
    "startsWith",
    "endsWith",
    "indexOf",
    "slice",
    "split",
];

/// The methods of a list.
const LIST_METHODS: [&str; 4] = ["join", "includes", "indexOf", "slice"];

/// The methods of a date. The data of a render is JSON, where a date is a text, so no
/// value has them here: they are in the list to read the same templates as Node.js does.
const DATE_METHODS: [&str; 1] = ["format"];

/// The only methods that take a function, and only as `item => expression`, which is
/// checked as any other expression.
const LIST_TESTS: [&str; 2] = ["some", "every"];

/// The names refused anywhere, as a name, a member or an item of a list.
pub(crate) const FORBIDDEN_NAMES: [&str; 7] = [
    "constructor",
    "prototype",
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
];

/// The error of a render that writes too much.
const WRITES_TOO_MUCH: &str = "The template writes more than 100000 characters";

/// The error of a render that runs for too long.
const DOES_TOO_MUCH: &str = "The template does too much";

/// The error of reading a member of `null` or `undefined`.
const NO_VALUE: (&str, &str) = ("There is no value to read \"", "\" from");

/// The error of a method that the value does not have.
const NO_METHOD: (&str, &str) = ("\"", "()\" does not exist in this value");

/// The error of an expression the evaluator refuses.
const FORBIDDEN_KIND: &str = "The template has a forbidden ";

/// Read a template, failing for what is not in the list. The tags of `tags`, the ones of
/// Edge and of the application, are refused by their name even without `(`.
pub(crate) fn compile(source: &str, filename: &str, tags: &TagSet) -> Result<Template, ViewError> {
    if utf16_len(source) > MAX_TEMPLATE {
        return Err(fail(
            SafeTemplateReason::Limit,
            format!("The template has more than {MAX_TEMPLATE} characters"),
            1,
            None,
        ));
    }

    // `@name(` is always a tag. Anything else may be just a text, as in `@athenna (framework)`,
    // unless a tag has the name.
    for (index, line) in source.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);

        if let Some((name, call)) = tag_of(line)
            && !TAGS.contains(&name)
            && !name.starts_with("end")
            && (call || tags.kind(name).is_some() || DROPPED_TAGS.contains(&name))
        {
            return Err(forbidden(&format!("@{name}"), index + 1));
        }
    }

    static TAGS_SET: LazyLock<TagSet> = LazyLock::new(|| {
        let tags = built_in()
            .into_iter()
            .filter(|(name, _)| TAGS.contains(&name.as_str()))
            .collect();

        TagSet::new(Arc::new(tags), Arc::default(), Vec::new())
    });

    let template = compile_with(source, filename, &TAGS_SET)
        .map_err(|error| fail(SafeTemplateReason::Syntax, error.message, error.line, None))?;

    nodes(&template.nodes)?;

    Ok(template)
}

/// The name of the tag a line starts with, and whether `(` follows it right away, as the
/// expression `^\s*@!?([a-zA-Z._]+)(\(|\s*\(|\s*$)` of JavaScript reads it.
fn tag_of(line: &str) -> Option<(&str, bool)> {
    let rest = line.trim_start_matches(is_js_space).strip_prefix('@')?;
    let rest = rest.strip_prefix('!').unwrap_or(rest);
    let end = rest
        .find(|char: char| !(char.is_ascii_alphabetic() || matches!(char, '.' | '_')))
        .unwrap_or(rest.len());
    let (name, after) = rest.split_at(end);

    if name.is_empty() {
        return None;
    }

    if after.starts_with('(') {
        return Some((name, true));
    }

    let after = after.trim_start_matches(is_js_space);

    (after.is_empty() || after.starts_with('(')).then_some((name, false))
}

/// Check the nodes of a template: texts, `{{ }}`, `@if` and `@each`, and nothing else.
fn nodes(nodes: &[Node]) -> Result<(), ViewError> {
    for node in nodes {
        match node {
            Node::Text(_) => {}
            Node::Output { expr, at, .. } => expression(expr, at.line)?,
            Node::If {
                branches,
                otherwise,
            } => {
                for branch in branches {
                    expression(&branch.test, branch.at.line)?;
                    self::nodes(&branch.body)?;
                }

                if let Some(otherwise) = otherwise {
                    self::nodes(otherwise)?;
                }
            }
            Node::Each {
                item,
                index,
                list,
                body,
                otherwise,
                after,
                at,
            } => {
                name(item, at.line)?;

                if let Some(index) = index {
                    name(index, at.line)?;
                }

                // Only the tags of Edge are read, so an `@else` is never one of the
                // application.
                if *after {
                    return Err(forbidden("@else", at.line));
                }

                expression(list, at.line)?;
                self::nodes(body)?;

                if let Some(otherwise) = otherwise {
                    self::nodes(otherwise)?;
                }
            }
            // Only the tags of the list are read, so none of these is ever here: they are
            // refused all the same.
            Node::Let { at, .. } => return Err(forbidden("@let", at.line)),
            Node::Include { at, .. } => return Err(forbidden("@include", at.line)),
            Node::Run { at, .. } => return Err(forbidden("@eval", at.line)),
            Node::Component(component) => {
                return Err(forbidden("@component", component.at.line));
            }
            Node::Inject { at, .. } => return Err(forbidden("@inject", at.line)),
            Node::NewError { at, .. } => return Err(forbidden("@newError", at.line)),
            Node::Stack { at, .. } => return Err(forbidden("@stack", at.line)),
            Node::Push { at, .. } => return Err(forbidden("@pushTo", at.line)),
            Node::Tag(tag) => return Err(forbidden(&format!("@{}", tag.name), tag.at.line)),
        }
    }

    Ok(())
}

/// Check an expression: what is not here is refused, with the name JavaScript gives it.
fn expression(expr: &Expr, line: usize) -> Result<(), ViewError> {
    let check = |expr: &Expr| expression(expr, line);

    match expr {
        Expr::Undefined | Expr::Null | Expr::Bool(_) | Expr::Number(_) | Expr::String(_) => Ok(()),
        Expr::Template(_, exprs) => exprs.iter().try_for_each(check),
        Expr::Identifier(identifier) => name(identifier, line),
        Expr::Array(items) => items.iter().try_for_each(|item| single(item, line)),
        Expr::Object(_) => Err(kind("ObjectExpression", line)),
        Expr::Path(base, steps) => path(base, steps, line),
        Expr::Unary(operator, argument) => match operator {
            Unary::Not | Unary::Minus | Unary::Plus => check(argument),
            Unary::TypeOf | Unary::Void => Err(kind("UnaryExpression", line)),
            Unary::Await => Err(kind("AwaitExpression", line)),
        },
        Expr::Fold(first, rest) => {
            check(first)?;

            for (operator, expr) in rest {
                if !operator_allowed(*operator) {
                    return Err(kind(operator_kind(*operator), line));
                }

                check(expr)?;
            }

            Ok(())
        }
        Expr::Conditional(test, consequent, alternate) => {
            check(test)?;
            check(consequent)?;
            check(alternate)
        }
        Expr::Arrow(_) => Err(kind("ArrowFunctionExpression", line)),
        Expr::Assign(..) => Err(kind("AssignmentExpression", line)),
        Expr::Sequence(_) => Err(kind("SequenceExpression", line)),
    }
}

/// Whether an operator is in the list: all but `**` and `in`.
pub(crate) fn operator_allowed(operator: Operator) -> bool {
    match operator {
        Operator::Logical(_) => true,
        Operator::Binary(binary) => match binary {
            Binary::Add
            | Binary::Subtract
            | Binary::Multiply
            | Binary::Divide
            | Binary::Remainder
            | Binary::LooseEqual
            | Binary::LooseNotEqual
            | Binary::StrictEqual
            | Binary::StrictNotEqual
            | Binary::Less
            | Binary::LessEqual
            | Binary::Greater
            | Binary::GreaterEqual => true,
            Binary::Power | Binary::In => false,
        },
    }
}

/// The name JavaScript gives to an expression with an operator.
pub(crate) fn operator_kind(operator: Operator) -> &'static str {
    match operator {
        Operator::Logical(_) => "LogicalExpression",
        Operator::Binary(_) => "BinaryExpression",
    }
}

/// An item of a list or an argument, which cannot be `...spread`.
fn single(item: &Item, line: usize) -> Result<(), ViewError> {
    match item {
        Item::Single(expr) => expression(expr, line),
        Item::Spread(_) => Err(kind("SpreadElement", line)),
    }
}

/// A value and the members and calls after it, from the last one to the value, as
/// JavaScript nests them: `a.b.trim()` is the call of `trim` on `a.b`. The arguments of
/// each call are checked after the value it is called on.
fn path(base: &Expr, steps: &[Step], line: usize) -> Result<(), ViewError> {
    let mut calls = Vec::new();
    let mut end = steps.len();
    let mut string = false;

    while let Some(step) = end.checked_sub(1).and_then(|last| steps.get(last)) {
        match step {
            Step::Member { key, .. } => {
                member(key, line)?;
                end -= 1;
            }
            Step::Call {
                arguments,
                optional,
            } => match end.checked_sub(2).and_then(|before| steps.get(before)) {
                // The callee is a member written with its name, as `name.trim`.
                Some(Step::Member {
                    key: Key::Name(method),
                    ..
                }) => {
                    name(method, line)?;

                    if !is_method(method) {
                        return Err(forbidden(&format!("{method}()"), line));
                    }

                    calls.push((arguments, Some(method)));
                    end -= 2;
                }
                Some(Step::Member { .. } | Step::Call { .. }) => {
                    return Err(forbidden("()", line));
                }
                // `String(value)`: the text of a value. The name is only special before `(`.
                None => match base {
                    Expr::Identifier(name) if &**name == "String" => {
                        if *optional || arguments.len() != 1 {
                            return Err(forbidden("String()", line));
                        }

                        calls.push((arguments, None));
                        string = true;
                        end = 0;
                    }
                    Expr::Identifier(name) => return Err(forbidden(&format!("{name}()"), line)),
                    _ => return Err(forbidden("()", line)),
                },
            },
        }
    }

    if !string {
        expression(base, line)?;
    }

    for (arguments, method) in calls.into_iter().rev() {
        match method {
            Some(method) if LIST_TESTS.contains(&&**method) => test(arguments, method, line)?,
            _ => arguments.iter().try_for_each(|item| single(item, line))?,
        }
    }

    Ok(())
}

/// The name of `a.name` or the position of `a[0]`: always written in the template, never
/// worked out, as in `a[b]` or `a['x' + 'y']`.
fn member(key: &Key, line: usize) -> Result<(), ViewError> {
    match key {
        Key::Name(key) => name(key, line),
        Key::Computed(expr) => match &**expr {
            Expr::Number(number) if number.fract() == 0.0 => Ok(()),
            _ => Err(fail(
                SafeTemplateReason::Forbidden,
                "Only a number may go inside of \"[ ]\"".into(),
                line,
                Some("[]".into()),
            )),
        },
    }
}

/// The `item => expression` of `some()` and `every()`.
fn test(arguments: &[Item], method: &str, line: usize) -> Result<(), ViewError> {
    let [Item::Single(Expr::Arrow(arrow))] = arguments else {
        return Err(forbidden(&format!("{method}()"), line));
    };

    let ([parameter], None) = (arrow.parameters.as_slice(), &arrow.rest) else {
        return Err(forbidden(&format!("{method}()"), line));
    };

    let Pattern::Name(item) = parameter else {
        return Err(fail(
            SafeTemplateReason::Syntax,
            "The item of a list needs a simple name".into(),
            line,
            None,
        ));
    };

    name(item, line)?;
    expression(&arrow.body, line)
}

/// A name that is not one of [`FORBIDDEN_NAMES`].
fn name(name: &str, line: usize) -> Result<(), ViewError> {
    match FORBIDDEN_NAMES.contains(&name) {
        true => Err(forbidden(name, line)),
        false => Ok(()),
    }
}

/// Whether a method is in the list, of any kind of value.
fn is_method(name: &str) -> bool {
    [
        TEXT_METHODS.as_slice(),
        &LIST_METHODS,
        &DATE_METHODS,
        &LIST_TESTS,
    ]
    .iter()
    .any(|methods| methods.contains(&name))
}

/// Whether a value has a method of the list, as a text has `trim()`.
pub(crate) fn has_method(value: &Value, name: &str) -> bool {
    match value {
        Value::String(_) => TEXT_METHODS.contains(&name),
        Value::Array(_) => LIST_METHODS.contains(&name) || LIST_TESTS.contains(&name),
        _ => false,
    }
}

/// The data of a render with nothing that the template may not read: the keys of
/// [`FORBIDDEN_NAMES`] are left out.
pub(crate) fn plain(data: Json) -> Json {
    match data {
        Json::Array(items) => Json::Array(items.into_iter().map(plain).collect()),
        Json::Object(entries) => Json::Object(
            entries
                .into_iter()
                .filter(|(key, _)| !FORBIDDEN_NAMES.contains(&key.as_str()))
                .map(|(key, value)| (key, plain(value)))
                .collect(),
        ),
        other => other,
    }
}

/// Render a template read by [`compile`] with its data alone: no globals, no properties nor
/// functions of the application, no other templates, and the limits of this module.
pub(crate) fn run(template: &Template, data: Json) -> Result<String, ViewError> {
    let _collector = Collector::start();
    let state = state(plain(data))?;
    let mut budget = Budget::new(Some(MAX_STEPS), MAX_TEXT);

    budget.safe = true;

    render(
        template,
        state,
        Globals::new(|_| None),
        &mut budget,
        Rc::new(NoPartials),
        Wait::Never,
    )
    .map_err(render_error)
}

/// The templates a template that is not trusted may include: none.
pub(crate) struct NoPartials;

impl Partials for NoPartials {
    fn partial(&self, name: &str) -> Result<Arc<Template>, PartialError> {
        Err(PartialError::Missing(name.into()))
    }
}

/// The error of a value without a member, as `user.name` without `user`.
pub(crate) fn no_value(key: &Value) -> String {
    format!("{}{}{}", NO_VALUE.0, key.to_js_string(), NO_VALUE.1)
}

/// The error of a value without a method, as `list.trim()`.
pub(crate) fn no_method(name: &str) -> String {
    format!("{}{name}{}", NO_METHOD.0, NO_METHOD.1)
}

/// The error of an expression the evaluator refuses, as `ObjectExpression`.
pub(crate) fn forbidden_kind(kind: &str) -> String {
    format!("{FORBIDDEN_KIND}{kind}")
}

/// Count what a render writes, failing past [`MAX_OUTPUT`] characters.
pub(crate) fn written(total: &mut usize, text: &str) -> Result<(), String> {
    *total = total.saturating_add(utf16_len(text));

    match *total > MAX_OUTPUT {
        true => Err(WRITES_TOO_MUCH.into()),
        false => Ok(()),
    }
}

/// The error of a render, with the reason and the subject its message has.
pub(crate) fn render_error(error: TemplateError) -> ViewError {
    let TemplateError { message, line, .. } = error;
    // A text of the template is written without a line: its limit is at the first one.
    let line = line.max(1);
    let between = |(start, end): (&str, &str)| {
        message
            .strip_prefix(start)
            .and_then(|rest| rest.strip_suffix(end))
            .map(String::from)
    };

    if [
        TOO_MANY_STEPS,
        TOO_LONG_TEXT,
        "Maximum call stack size exceeded",
    ]
    .contains(&&*message)
    {
        return fail(SafeTemplateReason::Limit, DOES_TOO_MUCH.into(), line, None);
    }

    if message == WRITES_TOO_MUCH {
        return fail(SafeTemplateReason::Limit, message, line, None);
    }

    if let Some(kind) = message.strip_prefix(FORBIDDEN_KIND) {
        let kind = kind.to_string();

        return fail(SafeTemplateReason::Forbidden, message, line, Some(kind));
    }

    let subject = between(NO_VALUE).or_else(|| between(NO_METHOD).map(|name| format!("{name}()")));

    fail(SafeTemplateReason::Value, message, line, subject)
}

fn fail(
    reason: SafeTemplateReason,
    message: String,
    line: usize,
    subject: Option<String>,
) -> ViewError {
    ViewError::SafeTemplate {
        reason,
        message,
        line,
        subject,
    }
}

fn forbidden(subject: &str, line: usize) -> ViewError {
    fail(
        SafeTemplateReason::Forbidden,
        format!("\"{subject}\" cannot be used in this template"),
        line,
        Some(subject.into()),
    )
}

fn kind(kind: &str, line: usize) -> ViewError {
    fail(
        SafeTemplateReason::Forbidden,
        forbidden_kind(kind),
        line,
        Some(kind.into()),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Render a template that did not go through the first gate, as if it had a mistake.
    fn unchecked(source: &str) -> Result<String, ViewError> {
        let Ok(template) = compile_with(source, "eval.edge", TagSet::built_in()) else {
            unreachable!("{source}")
        };

        run(&template, json!({ "name": "Ana", "list": [1, 2] }))
    }

    #[test]
    fn refuses_again_while_it_runs() {
        for (source, subject) in [
            ("{{ { a: 1 } }}", "ObjectExpression"),
            ("{{ (name = 'x') }}", "AssignmentExpression"),
            ("{{ (1, 2) }}", "SequenceExpression"),
            ("{{ typeof name }}", "UnaryExpression"),
            ("{{ 2 ** 2 }}", "BinaryExpression"),
            ("{{ 'a' in list }}", "BinaryExpression"),
            ("{{ [...list] }}", "SpreadElement"),
            ("{{ constructor }}", "Identifier"),
            ("{{ (x => x)(1) }}", "CallExpression"),
            ("{{ name.repeat(2) }}", "repeat()"),
            ("{{ list.map(x => x) }}", "map()"),
            ("{{ name.some(x => x) }}", "some()"),
            ("{{ JSON.stringify(list) }}", "stringify()"),
            ("@let(a = 1)", "tag"),
            ("@include('other')", "tag"),
            ("@eval(name)", "tag"),
            ("@newError('x')", "tag"),
            ("@stack('js')", "tag"),
        ] {
            assert!(
                matches!(
                    unchecked(source),
                    Err(ViewError::SafeTemplate { subject: Some(refused), .. }) if refused == subject
                ),
                "{source}: {:?}",
                unchecked(source)
            );
        }

        // What the list has runs.
        assert_eq!(
            unchecked("{{ name.toUpperCase() }} {{ list.some(x => x > 1) }} {{ String(list) }}"),
            Ok("ANA true 1,2".into())
        );
    }

    #[test]
    fn reads_a_tag_at_the_start_of_a_line_as_javascript() {
        assert_eq!(tag_of("@if(a)"), Some(("if", true)));
        assert_eq!(tag_of(" \t@!button()"), Some(("button", true)));
        assert_eq!(tag_of("@include ('x')"), Some(("include", false)));
        assert_eq!(tag_of("@include"), Some(("include", false)));
        assert_eq!(tag_of("@include \u{a0}"), Some(("include", false)));
        assert_eq!(tag_of("@athenna is nice"), None);
        assert_eq!(tag_of("mail @athenna(x)"), None);
        assert_eq!(tag_of("@ if(a)"), None);
        assert_eq!(tag_of("@x.y_z("), Some(("x.y_z", true)));
    }
}
