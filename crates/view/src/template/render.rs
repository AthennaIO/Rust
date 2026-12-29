//! Render a [`Template`] with the data of a render.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexMap;

use athenna_common::Exception;

use super::{AppTag, At, Branch, Component, Node, Template, TemplateError};
use crate::engine::ast::{Expr, Pattern};
use crate::engine::escape;
use crate::engine::eval::{Budget, Function, Globals, Part, Scope, Write, bind, eval};
use crate::engine::props::props;
use crate::engine::value::{Object, Value, new_entries, ordered, own_entries};
use crate::safe;
use crate::tag::{Children, Rendered, TagCall};
use crate::wait::{CANCELLED, Wait, cancellable, drive};

/// Where the templates of `@include` and `@component` come from.
pub(crate) trait Partials {
    /// The template of a name.
    fn partial(&self, name: &str) -> Result<Arc<Template>, PartialError>;
}

/// Why `@include` has no template.
#[derive(Debug)]
pub(crate) enum PartialError {
    /// No template has the name: the error is at the `@include`.
    Missing(String),
    /// The template has a mistake: the error is in it, at its own line.
    Template(TemplateError),
}

/// What the templates of one render share.
struct Shared {
    /// Where the templates of `@include` and `@component` come from.
    partials: Rc<dyn Partials>,
    /// The stacks of `@stack`.
    stacks: RefCell<Stacks>,
    /// The error of a slot, with its own file and line, until the template that called the
    /// slot gives it instead of an error of its own.
    failure: RefCell<Option<TemplateError>>,
    /// How the render waits for the async tags.
    wait: Wait,
}

/// Render a template. The caller holds a [`Collector`](crate::engine::value::Collector)
/// from before it made the values of `state`.
pub(crate) fn render(
    template: &Template,
    mut state: IndexMap<Arc<str>, Value>,
    globals: Rc<Globals>,
    budget: &mut Budget,
    partials: Rc<dyn Partials>,
    wait: Wait,
) -> Result<String, TemplateError> {
    refuse_await(template, budget)?;

    // As Edge, `$context` is an object the templates of the render share, and that a
    // component gives to its slots. A template that is not trusted reads its data alone.
    if !budget.safe {
        state.insert(
            "$context".into(),
            Value::Object(new_entries(IndexMap::new())),
        );
    }

    let shared = Rc::new(Shared {
        partials,
        stacks: RefCell::default(),
        failure: RefCell::default(),
        wait,
    });
    let scope = Scope::new(state, globals).child();
    let mut output = String::new();
    let mut renderer = Renderer {
        filename: template.filename.clone(),
        budget,
        output: &mut output,
        shared: &shared,
    };

    renderer.nodes(&template.nodes, &scope)?;

    // As Edge, one line break at the start and one at the end are dropped, and then the
    // stacks are written where their `@stack` is.
    let output = output
        .strip_prefix("\r\n")
        .or_else(|| output.strip_prefix('\n'))
        .unwrap_or(&output);
    let output = output
        .strip_suffix("\r\n")
        .or_else(|| output.strip_suffix('\n'))
        .unwrap_or(output);
    let output = shared.stacks.borrow_mut().fill(output.to_string());

    budget.text(output.len()).map_err(|message| TemplateError {
        message,
        filename: template.filename.clone(),
        line: 1,
        column: 0,
    })?;

    Ok(output)
}

/// What a render writes, and its limits.
struct Renderer<'a> {
    /// The name of the template it writes, for its errors.
    filename: Arc<str>,
    budget: &'a mut Budget,
    output: &'a mut String,
    shared: &'a Rc<Shared>,
}

impl Renderer<'_> {
    fn error(&self, message: String, at: At) -> TemplateError {
        // A slot that failed left its own error, with its own file and line.
        if let Some(failure) = self
            .shared
            .failure
            .borrow_mut()
            .take_if(|failure| failure.message == message)
        {
            return failure;
        }

        TemplateError {
            message,
            filename: self.filename.clone(),
            line: at.line,
            column: at.column,
        }
    }

    fn write(&mut self, text: &str, at: At) -> Result<(), TemplateError> {
        self.budget
            .output(text)
            .map_err(|message| self.error(message, at))?;
        self.output.push_str(text);
        self.budget
            .text(self.output.len())
            .map_err(|message| self.error(message, at))
    }

    fn nodes(&mut self, nodes: &[Node], scope: &Scope) -> Result<(), TemplateError> {
        for node in nodes {
            self.node(node, scope)?;
        }

        Ok(())
    }

    /// The nodes of a block, as the body of `@if`, with names of their own.
    fn block(&mut self, nodes: &[Node], scope: &Scope, at: At) -> Result<(), TemplateError> {
        self.budget
            .enter()
            .map_err(|message| self.error(message, at))?;
        let result = self.nodes(nodes, &scope.child());
        self.budget.leave();

        result
    }

    /// What the nodes of a block write, apart from the output, as the body of `@pushTo`.
    fn capture(&mut self, nodes: &[Node], scope: &Scope, at: At) -> Result<String, TemplateError> {
        let mut output = String::new();
        let mut renderer = Renderer {
            filename: self.filename.clone(),
            budget: &mut *self.budget,
            output: &mut output,
            shared: self.shared,
        };

        renderer.block(nodes, scope, at)?;

        Ok(output)
    }

    fn eval(&mut self, expr: &Expr, scope: &Scope, at: At) -> Result<Value, TemplateError> {
        // A text made from a value that stopped before its end never leaves the expression,
        // as into the test of an `@if` or the arguments of a tag.
        eval(expr, scope, self.budget)
            .and_then(|value| self.budget.text(0).map(|()| value))
            .map_err(|message| self.error(message, at))
    }

    /// One node. Each kind has a function of its own, so a block inside another takes
    /// little of the stack.
    fn node(&mut self, node: &Node, scope: &Scope) -> Result<(), TemplateError> {
        // The second gate of a template that is not trusted: only the nodes of its list run.
        if self.budget.safe
            && !matches!(
                node,
                Node::Text(_) | Node::Output { .. } | Node::If { .. } | Node::Each { .. }
            )
        {
            return Err(self.error(safe::forbidden_kind("tag"), At::default()));
        }

        match node {
            Node::Text(text) => self.write(text, At::default()),
            Node::Output { expr, escape, at } => self.output(expr, *escape, scope, *at),
            Node::If {
                branches,
                otherwise,
            } => self.condition(branches, otherwise.as_deref(), scope),
            Node::Each {
                item,
                index,
                list,
                body,
                otherwise,
                after,
                at,
            } => self.each(
                (item, index.as_ref()),
                list,
                body,
                (otherwise.as_deref(), *after),
                scope,
                *at,
            ),
            Node::Let { pattern, value, at } => self.define(pattern, value, scope, *at),
            Node::Include { test, name, at } => self.include(test.as_ref(), name, scope, *at),
            Node::Run { expr, at } => self.run(expr, scope, *at),
            Node::Component(component) => self.component(component, scope),
            Node::Inject { value, at } => self.inject(value, scope, *at),
            Node::NewError { message, place, at } => self.new_error(message, place, scope, *at),
            Node::Stack { name, at } => self.stack(name, scope, *at),
            Node::Push {
                name,
                body,
                once,
                at,
            } => self.push(name, body, *once, scope, *at),
            Node::Tag(tag) => self.app_tag(tag, scope),
        }
    }

    /// `{{ expression }}` and `{{{ expression }}}`.
    #[inline(never)]
    fn output(
        &mut self,
        expr: &Expr,
        escaped: bool,
        scope: &Scope,
        at: At,
    ) -> Result<(), TemplateError> {
        match self.eval(expr, scope, at)? {
            Value::Safe(text) => self.write(&text, at),
            value if escaped => self.write(&escape(&value.to_js_string()), at),
            value => self.write(&value.to_js_string(), at),
        }
    }

    /// `@if`, `@elseif`, `@else` and `@unless`.
    #[inline(never)]
    fn condition(
        &mut self,
        branches: &[Branch],
        otherwise: Option<&[Node]>,
        scope: &Scope,
    ) -> Result<(), TemplateError> {
        for branch in branches {
            if self.eval(&branch.test, scope, branch.at)?.truthy() {
                return self.block(&branch.body, scope, branch.at);
            }
        }

        match otherwise {
            Some(nodes) => {
                let at = branches.first().map(|branch| branch.at).unwrap_or_default();

                self.block(nodes, scope, at)
            }
            None => Ok(()),
        }
    }

    /// `@each`, with its `@else`.
    #[inline(never)]
    fn each(
        &mut self,
        (item, index): (&Arc<str>, Option<&Arc<str>>),
        list: &Expr,
        body: &[Node],
        (otherwise, after): (Option<&[Node]>, bool),
        scope: &Scope,
        at: At,
    ) -> Result<(), TemplateError> {
        let list = self.eval(list, scope, at)?;
        // The keys of an object are put in order before the first one, which counts them all.
        let counted = match &list {
            Value::Object(object) => {
                let length = object.borrow().len();

                self.budget
                    .charge(length)
                    .map_err(|message| self.error(message, at))?;

                true
            }
            _ => false,
        };
        let mut entries = entries(&list).peekable();

        if entries.peek().is_none() {
            return match otherwise {
                Some(nodes) if !after => self.block(nodes, scope, at),
                _ => Ok(()),
            };
        }

        for (value, key) in entries {
            self.budget
                .charge(usize::from(!counted))
                .map_err(|message| self.error(message, at))?;

            let iteration = scope.child();

            iteration.define(item.clone(), value);

            if let Some(index) = index {
                iteration.define(index.clone(), key);
            }

            self.budget
                .enter()
                .map_err(|message| self.error(message, at))?;
            let result = self.nodes(body, &iteration);
            self.budget.leave();

            result?;
        }

        match otherwise {
            Some(nodes) if after => self.block(nodes, scope, at),
            _ => Ok(()),
        }
    }

    /// A tag of the application: its arguments as JSON, its children in a block of their
    /// own when it asks for them, and what it writes.
    #[inline(never)]
    fn app_tag(&mut self, tag: &AppTag, scope: &Scope) -> Result<(), TemplateError> {
        let at = tag.at;

        if tag.tag.waits() {
            match &self.shared.wait {
                Wait::Never => {
                    let message = format!(
                        "The tag @{}() is async: render the view with .await",
                        tag.name
                    );

                    return Err(self.error(message, at));
                }
                Wait::Here => {
                    let message = format!(
                        "The tag @{}() is async: render the view inside a runtime of Tokio",
                        tag.name
                    );

                    return Err(self.error(message, at));
                }
                Wait::Thread(_, cancel) if cancel.cancelled() => {
                    return Err(self.error(CANCELLED.into(), at));
                }
                Wait::Thread(..) => {}
            }
        }

        let mut arguments = Vec::with_capacity(tag.arguments.len());

        for argument in &tag.arguments {
            let value = self.eval(argument, scope, at)?;
            let json = value
                .to_json()
                .map_err(|message| self.error(message, at))?
                .unwrap_or_default();

            arguments.push(json);
        }

        self.budget
            .enter()
            .map_err(|message| self.error(message, at))?;

        // The tag owns what its children need, and the budget while it runs. As Edge, the
        // children are in the block of the tag: a `@let` of theirs stays after it.
        let children = tag.body.clone().map(|body| {
            let scope = scope.clone();
            let shared = self.shared.clone();
            let filename = self.filename.clone();

            Box::new(move |budget: &mut Budget| {
                let mut output = String::new();
                let mut renderer = Renderer {
                    filename: filename.clone(),
                    budget,
                    output: &mut output,
                    shared: &shared,
                };

                renderer
                    .budget
                    .enter()
                    .map_err(|message| renderer.error(message, at))?;
                let result = renderer.nodes(&body, &scope);
                renderer.budget.leave();

                result.map(|()| output)
            }) as Children
        });
        let budget = std::mem::take(&mut *self.budget);
        let mut call = TagCall::new(tag.name.clone(), arguments, children, budget);
        let result = match tag.tag.render(&mut call) {
            Rendered::Done(result) => result,
            Rendered::Waiting(future) => match &self.shared.wait {
                Wait::Thread(handle, cancel) => drive(
                    handle,
                    cancellable(future, cancel, Err(Exception::new(CANCELLED))),
                ),
                Wait::Never | Wait::Here => Err(Exception::new(CANCELLED)),
            },
        };
        let (output, failure, budget) = call.finish();

        *self.budget = budget;
        self.budget.leave();

        match result {
            Ok(()) => self.write(&output, at),
            // A child that failed gives its own error, with its own file and line.
            Err(exception) => match failure {
                Some(failure) if failure.message == exception.to_string() => Err(failure),
                _ => Err(self.error(exception.to_string(), at)),
            },
        }
    }

    /// `@let`.
    #[inline(never)]
    fn define(
        &mut self,
        pattern: &Pattern,
        value: &Expr,
        scope: &Scope,
        at: At,
    ) -> Result<(), TemplateError> {
        let value = self.eval(value, scope, at)?;

        bind(pattern, value, scope, self.budget, Write::Define)
            .map_err(|message| self.error(message, at))
    }

    /// `@assign` and `@eval`.
    #[inline(never)]
    fn run(&mut self, expr: &Expr, scope: &Scope, at: At) -> Result<(), TemplateError> {
        self.eval(expr, scope, at).map(drop)
    }
}

impl Renderer<'_> {
    /// `@include` and `@includeIf`: the other template writes here, with the state of this
    /// one and a copy of the names of the block.
    #[inline(never)]
    fn include(
        &mut self,
        test: Option<&Expr>,
        name: &Expr,
        scope: &Scope,
        at: At,
    ) -> Result<(), TemplateError> {
        if let Some(test) = test
            && !self.eval(test, scope, at)?.truthy()
        {
            return Ok(());
        }

        let name = self.eval(name, scope, at)?.to_js_string();

        // Before the template is read, as reading it takes the stack too.
        self.budget
            .enter()
            .map_err(|message| self.error(message, at))?;

        let result = match self.partial(&name, at) {
            Ok(partial) => self.write_template(&partial, &scope.partial()),
            Err(error) => Err(error),
        };

        self.budget.leave();

        result
    }

    /// The template of `@include` or `@component`, refused when a render with `.sync()`
    /// cannot run it.
    fn partial(&self, name: &str, at: At) -> Result<Arc<Template>, TemplateError> {
        let partial = match self.shared.partials.partial(name) {
            Ok(partial) => partial,
            Err(PartialError::Missing(message)) => return Err(self.error(message, at)),
            Err(PartialError::Template(error)) => return Err(error),
        };

        refuse_await(&partial, self.budget)?;

        Ok(partial)
    }

    /// Write another template here, with the names it sees.
    fn write_template(&mut self, template: &Template, scope: &Scope) -> Result<(), TemplateError> {
        let mut renderer = Renderer {
            filename: template.filename.clone(),
            budget: &mut *self.budget,
            output: &mut *self.output,
            shared: self.shared,
        };

        renderer.nodes(&template.nodes, scope)
    }

    /// `@component(name, props)`: the template of the component writes here. It sees only
    /// its props, `$slots`, `$props`, `$caller`, `$context` and the globals.
    #[inline(never)]
    fn component(&mut self, component: &Component, scope: &Scope) -> Result<(), TemplateError> {
        let at = component.at;
        let name = self.eval(&component.name, scope, at)?.to_js_string();

        // Before the template is read, as reading it takes the stack too.
        self.budget
            .enter()
            .map_err(|message| self.error(message, at))?;

        let result = self.write_component(component, &name, scope);

        self.budget.leave();

        result
    }

    fn write_component(
        &mut self,
        component: &Component,
        name: &str,
        scope: &Scope,
    ) -> Result<(), TemplateError> {
        let at = component.at;
        // As Edge, the template is found before the props are read.
        let template = self.partial(name, at)?;
        let values = match &component.props {
            Some(props) => self.eval(props, scope, at)?,
            None => Value::Object(new_entries(IndexMap::new())),
        };
        let context = scope.get("$context");
        let caller = Value::object(IndexMap::from([
            (Arc::from("filename"), Value::String(self.filename.clone())),
            (Arc::from("line"), Value::from(at.line)),
            (Arc::from("col"), Value::from(0_usize)),
        ]));
        let mut state: IndexMap<Arc<str>, Value> = own_entries(&values).into_iter().collect();

        state.insert("$slots".into(), self.slots(component, scope, &context));
        state.insert("$caller".into(), caller);
        state.insert("$props".into(), props(values));
        state.insert("$context".into(), context);

        self.write_template(&template, &scope.isolated(state).child())
    }

    /// `$slots`: a function for each slot, and the `$context` the component gives them.
    fn slots(&self, component: &Component, scope: &Scope, context: &Value) -> Value {
        let slots = new_entries(IndexMap::new());
        // `Object.assign({}, $context)`.
        let copy = Value::Object(new_entries(own_entries(context).into_iter().collect()));

        slots.borrow_mut().insert("$context".into(), copy);

        for slot in &component.slots {
            let function = match &slot.body {
                Some(body) => Value::Function(Rc::new(Function::Part(Box::new(SlotPart {
                    body: body.clone(),
                    filename: self.filename.clone(),
                    scope: scope.clone(),
                    parameter: slot.parameter.clone(),
                    slots: slots.clone(),
                    shared: self.shared.clone(),
                })))),
                // As Edge, a slot with nothing is a plain function, even with `.await`.
                None => Function::native(&slot.name, |_| Ok(Value::string(""))),
            };

            slots.borrow_mut().insert(slot.name.clone(), function);
        }

        Value::Object(slots)
    }

    /// `@inject(values)`: put the values in the `$context` of the slots.
    #[inline(never)]
    fn inject(&mut self, value: &Expr, scope: &Scope, at: At) -> Result<(), TemplateError> {
        let slots = scope.get("$slots");
        let context = match &slots {
            Value::Object(slots) => slots.borrow().get("$context").cloned().unwrap_or_default(),
            _ => Value::Undefined,
        };

        if !context.truthy() {
            return Err(self.error(
                "Cannot use \"@inject\" outside of a component scope".into(),
                at,
            ));
        }

        let value = self.eval(value, scope, at)?;

        if let Value::Object(context) = &context {
            let pairs = own_entries(&value);

            context.borrow_mut().extend(pairs);
        }

        Ok(())
    }

    /// `@newError(message, filename, line, column)`.
    #[inline(never)]
    fn new_error(
        &mut self,
        message: &Expr,
        place: &[Option<Expr>; 3],
        scope: &Scope,
        at: At,
    ) -> Result<(), TemplateError> {
        let message = self.eval(message, scope, at)?.to_js_string();
        let mut values = Vec::with_capacity(3);

        for expr in place {
            values.push(match expr {
                Some(expr) => Some(self.eval(expr, scope, at)?),
                None => None,
            });
        }

        let number = |value: Option<&Value>, default: usize| match value {
            Some(value) => {
                let number = value.to_number();

                if number.is_finite() && number >= 0.0 {
                    // A line or a column, never past what fits.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let number = number.min(usize::MAX as f64) as usize;

                    number
                } else {
                    0
                }
            }
            None => default,
        };

        Err(TemplateError {
            message,
            filename: match &values[0] {
                Some(filename) => filename.to_js_string().into(),
                None => self.filename.clone(),
            },
            line: number(values[1].as_ref(), at.line),
            column: number(values[2].as_ref(), at.column),
        })
    }

    /// `@stack(name)`: a mark, where the stack is written when the render ends.
    #[inline(never)]
    fn stack(&mut self, name: &Expr, scope: &Scope, at: At) -> Result<(), TemplateError> {
        let name = self.eval(name, scope, at)?.to_js_string();
        let created = self.shared.stacks.borrow_mut().create(&name);

        created.map_err(|message| self.error(message, at))?;
        self.write(&placeholder(&name), at)
    }

    /// `@pushTo(name)` and `@pushOnceTo(name)`. As Edge, the body of `@pushOnceTo` runs
    /// each time, and only its first text goes to the stack.
    #[inline(never)]
    fn push(
        &mut self,
        name: &Expr,
        body: &[Node],
        once: bool,
        scope: &Scope,
        at: At,
    ) -> Result<(), TemplateError> {
        let name = self.eval(name, scope, at)?.to_js_string();
        let content = self.capture(body, scope, at)?;
        let mut stacks = self.shared.stacks.borrow_mut();

        if once {
            stacks.push_once(&name, (self.filename.clone(), at), content);
        } else {
            stacks.push(&name, content);
        }

        Ok(())
    }
}

/// A slot of a component, as a function of `$slots`.
struct SlotPart {
    body: Arc<[Node]>,
    /// The template the slot was written in.
    filename: Arc<str>,
    /// The names where the slot was written: a slot sees the ones of its template, not the
    /// ones of the component.
    scope: Scope,
    /// The name of its argument.
    parameter: Option<Arc<str>>,
    /// The `$slots` it is in, whose `$context` it sees.
    slots: Object,
    shared: Rc<Shared>,
}

impl Part for SlotPart {
    fn call(&self, arguments: Vec<Value>, budget: &mut Budget) -> Result<Value, String> {
        let scope = self.scope.child();

        if let Some(parameter) = &self.parameter {
            scope.define(
                parameter.clone(),
                arguments.into_iter().next().unwrap_or_default(),
            );
        }

        // `this.$context`, as Edge: the context the component gave to its slots.
        let context = self.slots.borrow().get("$context").cloned();

        scope.define("$context".into(), context.unwrap_or_default());

        let mut output = String::new();
        let mut renderer = Renderer {
            filename: self.filename.clone(),
            budget: &mut *budget,
            output: &mut output,
            shared: &self.shared,
        };

        if let Err(error) = renderer.nodes(&self.body, &scope) {
            let message = error.message.clone();

            *self.shared.failure.borrow_mut() = Some(error);

            return Err(message);
        }

        let text = Value::string(output);

        // As Edge, a slot is an async function in a render with `.await`.
        Ok(if budget.sync {
            text
        } else {
            Value::Promise(Rc::new(text))
        })
    }

    fn release(self: Box<Self>, stack: &mut Vec<Value>) {
        let SlotPart { scope, slots, .. } = *self;

        scope.release(stack);

        if let Ok(cell) = Rc::try_unwrap(slots) {
            cell.into_inner().take(stack);
        }
    }
}

/// The stacks of a render.
#[derive(Default)]
struct Stacks {
    /// The stacks of `@stack`, in their order, with what was pushed to them.
    created: IndexMap<String, Vec<String>>,
    /// What was pushed to a stack before its `@stack`.
    seeded: HashMap<String, Vec<String>>,
    /// The `@pushOnceTo` tags that already pushed, by stack: their template and place.
    sources: HashMap<String, HashSet<(Arc<str>, At)>>,
}

impl Stacks {
    /// `@stack(name)`: a stack has one.
    fn create(&mut self, name: &str) -> Result<(), String> {
        if self.created.contains_key(name) {
            return Err(format!(
                "Cannot declare stack \"{name}\" for multiple times"
            ));
        }

        let seeded = self.seeded.remove(name).unwrap_or_default();

        self.created.insert(name.to_string(), seeded);

        Ok(())
    }

    fn push(&mut self, name: &str, content: String) {
        match self.created.get_mut(name) {
            Some(contents) => contents.push(content),
            None => self
                .seeded
                .entry(name.to_string())
                .or_default()
                .push(content),
        }
    }

    fn push_once(&mut self, name: &str, source: (Arc<str>, At), content: String) {
        if self
            .sources
            .entry(name.to_string())
            .or_default()
            .insert(source)
        {
            self.push(name, content);
        }
    }

    /// Write each stack where its mark is: what was pushed to it, one per line.
    ///
    /// Edge writes it with `String.replace`, which reads `$&` and `$'` in what was pushed as
    /// patterns: here it is written as it is.
    fn fill(&mut self, mut output: String) -> String {
        for (name, contents) in std::mem::take(&mut self.created) {
            let placeholder = placeholder(&name);

            if let Some(start) = output.find(&placeholder) {
                output.replace_range(start..start + placeholder.len(), &contents.join("\n"));
            }
        }

        output
    }
}

/// The mark of a stack in the output, until the render ends.
fn placeholder(name: &str) -> String {
    format!("<!-- @edge.stacks.{name} -->")
}

/// As Edge: a render with `.sync()` cannot run a template with `await`, even where it is
/// never reached.
fn refuse_await(template: &Template, budget: &Budget) -> Result<(), TemplateError> {
    match template.awaits {
        Some(at) if budget.sync => Err(TemplateError {
            message:
                "Make sure to render the template with .await before using an await expression"
                    .into(),
            filename: template.filename.clone(),
            line: at.line,
            column: at.column,
        }),
        _ => Ok(()),
    }
}

/// The items `@each` reads, with their indexes or keys: the items of a list, the
/// characters of a text, or the values of an object. Anything else has none.
///
/// The characters of a text are made one at a time, as each one is a step: a long text
/// stops at the limit of steps before it makes them all.
fn entries(list: &Value) -> Box<dyn Iterator<Item = (Value, Value)>> {
    match list {
        // Up to the length it had at the start, or the end of the list when it got shorter, each
        // item as it is when reached, with no copy of the list.
        Value::Array(items) => {
            let items = items.clone();
            let length = items.borrow().len();

            Box::new((0..length).map_while(move |index| {
                let value = items.borrow().get(index).cloned()?;

                Some((value, Value::from(index)))
            }))
        }
        Value::String(text) => {
            let text = text.clone();
            let mut at = 0;

            Box::new(
                std::iter::from_fn(move || {
                    let char = text.get(at..)?.chars().next()?;

                    at += char.len_utf8();

                    Some(Value::string(char.to_string()))
                })
                .enumerate()
                .map(|(index, char)| (char, Value::from(index))),
            )
        }
        Value::Object(object) => Box::new(
            ordered(&object.borrow())
                .into_iter()
                .map(|(key, value)| (value, Value::String(key))),
        ),
        _ => Box::new(std::iter::empty()),
    }
}
