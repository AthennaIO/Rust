//! Run an [`Expr`] over the values of a template, with the rules of JavaScript.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexMap;

use super::ast::{
    Arrow, Binary, Expr, Item, Key, Logical, Operator, Pattern, Property, PropertyKey, Step,
    Target, Unary,
};
use super::methods;
use super::number::Number;
use super::stack::Stack;
use super::value::{
    Object, TEXT_STEP, TOO_LONG_TEXT, TOO_MANY_STEPS, TextLimit, Value, allow, measure,
    new_entries, ordered, release, stopped, written,
};
use crate::safe;

/// What went wrong while running an expression, as `user.name.foo is not a function`.
pub(crate) type Result<T> = std::result::Result<T, String>;

/// How deep expressions and the functions they call may go while running. A deeper one
/// fails, as in JavaScript, before it can fill the stack.
pub(crate) const MAX_DEPTH: usize = 256;

/// The longest text a render may make, in bytes, as the limit of JavaScript.
pub(crate) const MAX_TEXT: usize = 1 << 29;

/// A function of Rust that a template may call, as `Math.max`.
pub(crate) type NativeFn = dyn Fn(Vec<Value>, &mut Budget) -> Result<Value> + Send + Sync;

/// A function a template may call.
pub(crate) enum Function {
    /// A function of Rust.
    Native {
        /// Its name, for its text.
        name: Arc<str>,
        /// What it does with its arguments.
        call: Arc<NativeFn>,
    },
    /// An arrow function written in the template, with the names it sees.
    Arrow {
        /// The function.
        arrow: Arc<Arrow>,
        /// The names around it when it was written.
        scope: Scope,
    },
    /// A part of a template that writes when it is called, as a slot of a component.
    Part(Box<dyn Part>),
}

/// A part of a template that a function writes, as a slot of a component: it writes with
/// the names around it where it was written.
pub(crate) trait Part {
    /// Write the part, with the arguments of the call.
    fn call(&self, arguments: Vec<Value>, budget: &mut Budget) -> Result<Value>;

    /// Give the values the part holds to [`release`].
    fn release(self: Box<Self>, stack: &mut Vec<Value>);
}

impl fmt::Debug for Function {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.describe())
    }
}

impl Function {
    /// A value with a function of Rust.
    pub(crate) fn native(
        name: &str,
        call: impl Fn(Vec<Value>) -> Result<Value> + Send + Sync + 'static,
    ) -> Value {
        Function::metered(name, move |arguments, _| call(arguments))
    }

    /// A value with a function of Rust that counts its work in the budget of the render,
    /// as one that walks through a value.
    pub(crate) fn metered(
        name: &str,
        call: impl Fn(Vec<Value>, &mut Budget) -> Result<Value> + Send + Sync + 'static,
    ) -> Value {
        Value::Function(Rc::new(Function::Native {
            name: name.into(),
            call: Arc::new(call),
        }))
    }

    /// The name of a function of Rust, as `fn.name` reads it.
    pub(crate) fn name(&self) -> Option<&str> {
        match self {
            Function::Native { name, .. } => Some(name),
            Function::Arrow { .. } | Function::Part(_) => None,
        }
    }

    /// The text of the function, as `String(fn)` writes it.
    pub(crate) fn describe(&self) -> String {
        match self {
            Function::Native { name, .. } => format!("function {name}() {{ [native code] }}"),
            Function::Arrow { .. } => "() => { [template code] }".into(),
            Function::Part(_) => "function () { [template code] }".into(),
        }
    }

    /// Give the values this function holds to [`release`].
    pub(crate) fn release(self, stack: &mut Vec<Value>) {
        match self {
            Function::Arrow { scope, .. } => scope.release(stack),
            Function::Part(part) => part.release(stack),
            Function::Native { .. } => {}
        }
    }
}

/// What makes a global by its name, as `Math`.
pub(crate) type MakeGlobal = dyn Fn(&str) -> Option<Value>;

/// The names that are not in the data of a render, as `Math`: made once per render, on
/// their first use.
pub(crate) struct Globals {
    made: RefCell<IndexMap<Arc<str>, Value>>,
    make: Box<MakeGlobal>,
}

impl Globals {
    /// The globals that `make` gives by their names.
    pub(crate) fn new(make: impl Fn(&str) -> Option<Value> + 'static) -> Rc<Globals> {
        Rc::new(Globals {
            made: RefCell::default(),
            make: Box::new(make),
        })
    }

    fn get(&self, name: &str) -> Option<Value> {
        if let Some(value) = self.made.borrow().get(name) {
            return Some(value.clone());
        }

        let value = (self.make)(name)?;
        self.made.borrow_mut().insert(name.into(), value.clone());

        Some(value)
    }
}

impl Drop for Globals {
    fn drop(&mut self) {
        release(
            self.made
                .get_mut()
                .drain(..)
                .map(|(_, value)| value)
                .collect(),
        );
    }
}

/// The names a template sees: the innermost frame first, then the data of the render,
/// then the globals.
#[derive(Clone)]
pub(crate) struct Scope {
    frames: Vec<Object>,
    globals: Rc<Globals>,
}

impl Scope {
    /// A scope with the data of a render.
    pub(crate) fn new(state: IndexMap<Arc<str>, Value>, globals: Rc<Globals>) -> Scope {
        Scope {
            frames: vec![new_entries(state)],
            globals,
        }
    }

    /// The names a template of `@include` sees: the state itself, shared, and a copy of the
    /// names of the blocks, as the arguments of a function.
    pub(crate) fn partial(&self) -> Scope {
        let mut locals = IndexMap::new();

        for frame in self.frames.iter().skip(1) {
            for (name, value) in frame.borrow().iter() {
                locals.insert(name.clone(), value.clone());
            }
        }

        let mut frames: Vec<Object> = self.frames.first().cloned().into_iter().collect();

        frames.push(new_entries(locals));

        Scope {
            frames,
            globals: self.globals.clone(),
        }
    }

    /// The names a component sees: only its own state and the globals, not the names of
    /// the template that writes it.
    pub(crate) fn isolated(&self, state: IndexMap<Arc<str>, Value>) -> Scope {
        Scope::new(state, self.globals.clone())
    }

    /// Give the values of the frames only this scope holds to [`release`].
    pub(crate) fn release(self, stack: &mut Vec<Value>) {
        for frame in self.frames {
            if let Ok(cell) = Rc::try_unwrap(frame) {
                cell.into_inner().take(stack);
            }
        }
    }

    /// The same names, with a new frame for the names of a block.
    pub(crate) fn child(&self) -> Scope {
        let mut frames = self.frames.clone();
        frames.push(new_entries(IndexMap::new()));

        Scope {
            frames,
            globals: self.globals.clone(),
        }
    }

    /// The value of a name, `undefined` when nothing has it.
    pub(crate) fn get(&self, name: &str) -> Value {
        self.frames
            .iter()
            .rev()
            .find_map(|frame| frame.borrow().get(name).cloned())
            .or_else(|| self.globals.get(name))
            .unwrap_or_default()
    }

    /// Give a name a value in the innermost frame, as `@let` does.
    pub(crate) fn define(&self, name: Arc<str>, value: Value) {
        if let Some(frame) = self.frames.last() {
            frame.borrow_mut().insert(name, value);
        }
    }

    /// Change the value of a name where it lives, as `@assign` does. A name no frame has
    /// goes to the data of the render, so it lasts after the block.
    pub(crate) fn assign(&self, name: Arc<str>, value: Value) {
        let frame = self
            .frames
            .iter()
            .rev()
            .find(|frame| frame.borrow().contains_key(&name))
            .or_else(|| self.frames.first());

        if let Some(frame) = frame {
            frame.borrow_mut().insert(name, value);
        }
    }
}

/// The limits of a render.
#[derive(Debug)]
pub(crate) struct Budget {
    /// The steps left, when they are counted.
    pub(crate) steps: Option<u64>,
    /// The longest text the render may make, in bytes.
    pub(crate) max_text: usize,
    /// How deep the expressions and functions run now.
    depth: usize,
    /// How much of the stack the render took.
    stack: Stack,
    /// Whether the render was asked with `.sync()`, where a template with `await` fails.
    pub(crate) sync: bool,
    /// A template that is not trusted, of `Render::safe()`: only the list of
    /// [`crate::safe`] runs.
    pub(crate) safe: bool,
    /// What a template that is not trusted wrote, in UTF-16 units.
    written: usize,
    /// The same limit for the texts made from lists, which are made without a budget.
    _texts: TextLimit,
}

impl Default for Budget {
    fn default() -> Budget {
        Budget::new(None, MAX_TEXT)
    }
}

impl Budget {
    /// A budget with a count of steps, as a template that is not trusted has, and a
    /// longest text.
    pub(crate) fn new(steps: Option<u64>, max_text: usize) -> Budget {
        Budget {
            steps,
            max_text,
            depth: 0,
            stack: Stack::measure(),
            sync: false,
            safe: false,
            written: 0,
            _texts: TextLimit::set(max_text, steps.unwrap_or(u64::MAX)),
        }
    }

    /// Count steps, failing when none is left.
    pub(crate) fn charge(&mut self, steps: usize) -> Result<()> {
        // The work of the texts made from values since the last step counts too.
        let (work, over) = written();

        if over {
            return Err(TOO_LONG_TEXT.into());
        }

        if let Some(left) = &mut self.steps {
            let steps = u64::try_from(steps)
                .unwrap_or(u64::MAX)
                .saturating_add(work);

            if *left < steps {
                *left = 0;
                allow(0);
                return Err(TOO_MANY_STEPS.into());
            }

            *left -= steps;
            allow(*left);
        }

        Ok(())
    }

    /// Fail for a text longer than the render may make.
    pub(crate) fn text(&self, length: usize) -> Result<()> {
        if length > self.max_text {
            return Err(TOO_LONG_TEXT.into());
        }

        match stopped() {
            Some(error) => Err(error.into()),
            None => Ok(()),
        }
    }

    /// Count a text a template writes, failing when a template that is not trusted writes
    /// too much. A text made from a value that stopped before its end is never written.
    pub(crate) fn output(&mut self, text: &str) -> Result<()> {
        if let Some(error) = stopped() {
            return Err(error.into());
        }

        match self.safe {
            true => safe::written(&mut self.written, text),
            false => Ok(()),
        }
    }

    /// Go one level deeper, as a call or a block of a template, failing past [`MAX_DEPTH`]
    /// or past the most of the stack a render may use.
    pub(crate) fn enter(&mut self) -> Result<()> {
        self.charge(1)?;

        if self.depth >= MAX_DEPTH || self.stack.exhausted() {
            return Err("Maximum call stack size exceeded".into());
        }

        self.depth += 1;

        Ok(())
    }

    /// Come back one level.
    pub(crate) fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }
}

/// Run an expression.
pub(crate) fn eval(expr: &Expr, scope: &Scope, budget: &mut Budget) -> Result<Value> {
    budget.enter()?;
    let value = run(expr, scope, budget);
    budget.leave();

    value
}

// Each arm that runs other expressions is a function of its own: in a build without
// optimizations, a frame keeps room for the variables of every arm, and expressions nest.
fn run(expr: &Expr, scope: &Scope, budget: &mut Budget) -> Result<Value> {
    if budget.safe {
        refuse(expr)?;
    }

    Ok(match expr {
        Expr::Undefined => Value::Undefined,
        Expr::Null => Value::Null,
        Expr::Bool(value) => Value::Bool(*value),
        Expr::Number(value) => Value::number(*value),
        Expr::String(text) => Value::String(text.clone()),
        Expr::Template(texts, exprs) => template(texts, exprs, scope, budget)?,
        Expr::Identifier(name) => scope.get(name),
        Expr::Array(items) => Value::array(spread(items, scope, budget)?),
        Expr::Object(properties) => object(properties, scope, budget)?,
        Expr::Path(base, steps) => path(base, steps, scope, budget)?,
        Expr::Unary(operator, argument) => unary(*operator, argument, scope, budget)?,
        Expr::Fold(first, steps) => fold(first, steps, scope, budget)?,
        Expr::Conditional(test, yes, no) => {
            let branch = if eval(test, scope, budget)?.truthy() {
                yes
            } else {
                no
            };

            eval(branch, scope, budget)?
        }
        Expr::Arrow(arrow) => Value::Function(Rc::new(Function::Arrow {
            arrow: arrow.clone(),
            scope: scope.clone(),
        })),
        Expr::Assign(operator, target, value) => assign(*operator, target, value, scope, budget)?,
        Expr::Sequence(exprs) => sequence(exprs, scope, budget)?,
    })
}

/// The second gate of a template that is not trusted: what the list of `Render::safe()`
/// does not have is refused while it runs too, as a mistake in the first gate must not
/// open this one.
#[inline(never)]
fn refuse(expr: &Expr) -> Result<()> {
    let kind = match expr {
        Expr::Undefined
        | Expr::Null
        | Expr::Bool(_)
        | Expr::Number(_)
        | Expr::String(_)
        | Expr::Template(..)
        | Expr::Path(..)
        | Expr::Unary(Unary::Not | Unary::Minus | Unary::Plus, _)
        | Expr::Conditional(..)
        // An arrow is only called by `some()` and `every()`, the only methods that take one.
        | Expr::Arrow(_) => return Ok(()),
        Expr::Identifier(name) => match safe::FORBIDDEN_NAMES.contains(&&**name) {
            true => "Identifier",
            false => return Ok(()),
        },
        Expr::Array(items) => match items.iter().any(|item| matches!(item, Item::Spread(_))) {
            true => "SpreadElement",
            false => return Ok(()),
        },
        Expr::Fold(_, steps) => match steps.iter().find(|(op, _)| !safe::operator_allowed(*op)) {
            Some((operator, _)) => safe::operator_kind(*operator),
            None => return Ok(()),
        },
        Expr::Unary(Unary::TypeOf | Unary::Void, _) => "UnaryExpression",
        Expr::Unary(Unary::Await, _) => "AwaitExpression",
        Expr::Object(_) => "ObjectExpression",
        Expr::Assign(..) => "AssignmentExpression",
        Expr::Sequence(_) => "SequenceExpression",
    };

    Err(safe::forbidden_kind(kind))
}

#[inline(never)]
fn template(
    texts: &[Arc<str>],
    exprs: &[Expr],
    scope: &Scope,
    budget: &mut Budget,
) -> Result<Value> {
    let mut text = String::new();

    for (index, part) in texts.iter().enumerate() {
        text.push_str(part);

        if let Some(expr) = exprs.get(index) {
            let piece = eval(expr, scope, budget)?.to_js_string();

            budget.charge(piece.len() / TEXT_STEP)?;
            text.push_str(&piece);
            budget.text(text.len())?;
        }
    }

    Ok(Value::string(text))
}

#[inline(never)]
fn unary(operator: Unary, argument: &Expr, scope: &Scope, budget: &mut Budget) -> Result<Value> {
    let value = eval(argument, scope, budget)?;

    // A number read from a text goes through it.
    if let (Unary::Minus | Unary::Plus, Value::String(text) | Value::Safe(text)) =
        (operator, &value)
    {
        budget.charge(text.len() / TEXT_STEP)?;
    }

    Ok(match operator {
        Unary::Not => Value::Bool(!value.truthy()),
        Unary::Minus => match value {
            Value::Number(Number::Int(number)) if number != 0 => number
                .checked_neg()
                .map_or_else(|| Value::number(-value.to_number()), Value::from),
            other => Value::Number(Number::Float(-other.to_number())),
        },
        Unary::Plus => Value::number(value.to_number()),
        Unary::TypeOf => Value::string(value.type_of()),
        Unary::Void => Value::Undefined,
        Unary::Await => match value {
            Value::Promise(value) => (*value).clone(),
            other => other,
        },
    })
}

#[inline(never)]
fn fold(
    first: &Expr,
    steps: &[(Operator, Expr)],
    scope: &Scope,
    budget: &mut Budget,
) -> Result<Value> {
    let mut value = eval(first, scope, budget)?;

    for (operator, right) in steps {
        value = match operator {
            Operator::Logical(logical) => {
                let keep = match logical {
                    Logical::And => !value.truthy(),
                    Logical::Or => value.truthy(),
                    Logical::Nullish => !value.is_nullish(),
                };

                if keep {
                    value
                } else {
                    eval(right, scope, budget)?
                }
            }
            Operator::Binary(operator) => {
                let right = eval(right, scope, budget)?;

                binary(*operator, &value, &right, budget)?
            }
        };
    }

    Ok(value)
}

#[inline(never)]
fn sequence(exprs: &[Expr], scope: &Scope, budget: &mut Budget) -> Result<Value> {
    let mut last = Value::Undefined;

    for expr in exprs {
        last = eval(expr, scope, budget)?;
    }

    Ok(last)
}

/// The values of a list literal or of the arguments of a call, with `...` spread.
pub(crate) fn spread(items: &[Item], scope: &Scope, budget: &mut Budget) -> Result<Vec<Value>> {
    let mut values = Vec::with_capacity(items.len());

    for item in items {
        match item {
            Item::Single(expr) => values.push(eval(expr, scope, budget)?),
            Item::Spread(expr) => {
                let value = eval(expr, scope, budget)?;
                let items = iterate(&value)?;

                budget.charge(items.len())?;
                values.extend(items);
            }
        }
    }

    Ok(values)
}

/// The items of a value that `...` and `for of` read: a list, or the characters of a text.
pub(crate) fn iterate(value: &Value) -> Result<Vec<Value>> {
    match value {
        Value::Array(items) => Ok(items.borrow().to_vec()),
        Value::String(text) => Ok(text
            .chars()
            .map(|char| Value::string(char.to_string()))
            .collect()),
        other => Err(format!("{} is not iterable", other.to_js_string())),
    }
}

#[inline(never)]
fn object(properties: &[Property], scope: &Scope, budget: &mut Budget) -> Result<Value> {
    let mut entries = IndexMap::new();

    for property in properties {
        match property {
            Property::Pair(key, value) => {
                let key = property_key(key, scope, budget)?;
                let value = eval(value, scope, budget)?;

                entries.insert(key, value);
            }
            Property::Spread(value) => match eval(value, scope, budget)? {
                Value::Object(object) => {
                    let pairs = ordered(&object.borrow());

                    budget.charge(pairs.len())?;
                    entries.extend(pairs);
                }
                Value::Array(items) => {
                    let items = items.borrow();

                    budget.charge(items.len())?;
                    entries.extend(
                        items
                            .iter()
                            .enumerate()
                            .map(|(index, value)| (Arc::from(index.to_string()), value.clone())),
                    );
                }
                Value::String(text) => {
                    entries.extend(text.chars().enumerate().map(|(index, char)| {
                        (
                            Arc::from(index.to_string()),
                            Value::string(char.to_string()),
                        )
                    }));
                }
                _ => {}
            },
        }
    }

    Ok(Value::object(entries))
}

fn property_key(key: &PropertyKey, scope: &Scope, budget: &mut Budget) -> Result<Arc<str>> {
    Ok(match key {
        PropertyKey::Static(name) => name.clone(),
        PropertyKey::Computed(expr) => eval(expr, scope, budget)?.to_js_string().into(),
    })
}

fn member_key(key: &Key, scope: &Scope, budget: &mut Budget) -> Result<Value> {
    Ok(match key {
        Key::Name(name) => Value::String(name.clone()),
        Key::Computed(expr) => eval(expr, scope, budget)?,
    })
}

/// A value and the members and calls after it.
#[inline(never)]
fn path(base: &Expr, steps: &[Step], scope: &Scope, budget: &mut Budget) -> Result<Value> {
    let (mut value, skip) = match (base, steps.first()) {
        // `String(value)` in a template that is not trusted, which has no globals: the name
        // is only special before `(`, and a value of the data with the name stays a value.
        (Expr::Identifier(name), Some(Step::Call { arguments, .. }))
            if budget.safe && &**name == "String" =>
        {
            let argument = spread(arguments, scope, budget)?.into_iter().next();

            (
                Value::string(argument.unwrap_or_default().to_js_string()),
                1,
            )
        }
        _ => (eval(base, scope, budget)?, 0),
    };
    // The object and the key of the last member, so `name.trim()` calls a method of `name`.
    let mut member: Option<(Value, Value)> = None;

    for (index, step) in steps.iter().enumerate().skip(skip) {
        match step {
            Step::Member { key, optional } => {
                if *optional && value.is_nullish() {
                    return Ok(Value::Undefined);
                }

                let key = member_key(key, scope, budget)?;

                // As `renderSafe()` of Node.js: a method of nothing does not exist.
                if budget.safe && value.is_nullish() {
                    return Err(match steps.get(index + 1) {
                        Some(Step::Call { .. }) => safe::no_method(&key.to_js_string()),
                        _ => safe::no_value(&key),
                    });
                }

                // The `length` and the characters of a text are counted in UTF-16 units, which
                // goes through its bytes once, and a character out of ASCII is found from the
                // start of the text.
                if let Value::String(text) | Value::Safe(text) = &value {
                    let steps = match &key {
                        Value::String(name) if &**name == "length" => match measure(text).1 {
                            true => text.len() / 64,
                            false => 0,
                        },
                        Value::Number(number) => {
                            let (units, now) = measure(text);
                            let counted = if now { text.len() / 64 } else { 0 };
                            let found = match units == text.len() {
                                true => 0,
                                false => {
                                    (number.float().clamp(0.0, units as f64) as usize) / TEXT_STEP
                                }
                            };

                            counted + found
                        }
                        _ => 0,
                    };

                    budget.charge(steps)?;
                }

                let next = get(&value, &key)?;

                member = Some((std::mem::replace(&mut value, next), key));
            }
            Step::Call {
                arguments,
                optional,
            } => {
                let callee = std::mem::take(&mut value);
                let member = member.take();

                // A template that is not trusted only calls the methods of its list, on the
                // values of their kind.
                if budget.safe {
                    let Some((object, key)) = &member else {
                        return Err(safe::forbidden_kind("CallExpression"));
                    };
                    let name = key.to_js_string();

                    if !matches!(callee, Value::Undefined) || !safe::has_method(object, &name) {
                        return Err(safe::no_method(&name));
                    }

                    let arguments = spread(arguments, scope, budget)?;

                    value = methods::call(object, &name, arguments, budget)?;
                    continue;
                }

                if let Value::Function(function) = &callee {
                    let arguments = spread(arguments, scope, budget)?;

                    value = call_function(function, arguments, budget)?;
                    continue;
                }

                if let (Value::Undefined, Some((object, key))) = (&callee, &member) {
                    let name = key.to_js_string();

                    if methods::has(object, &name) {
                        let arguments = spread(arguments, scope, budget)?;

                        value = methods::call(object, &name, arguments, budget)?;
                        continue;
                    }
                }

                if *optional && callee.is_nullish() {
                    return Ok(Value::Undefined);
                }

                return Err(format!(
                    "{} is not a function",
                    describe(base, &steps[..index])
                ));
            }
        }
    }

    Ok(value)
}

/// The source of a callee, for the message `user.name.foo is not a function`.
fn describe(base: &Expr, steps: &[Step]) -> String {
    let mut text = match base {
        Expr::Identifier(name) => name.to_string(),
        Expr::Path(base, steps) => describe(base, steps),
        _ => "(intermediate value)".into(),
    };

    for step in steps {
        match step {
            Step::Member {
                key: Key::Name(name),
                ..
            } => {
                text.push('.');
                text.push_str(name);
            }
            Step::Member {
                key: Key::Computed(_),
                ..
            } => text.push_str("[...]"),
            Step::Call { .. } => text.push_str("(...)"),
        }
    }

    text
}

/// The index of a list or of a text that a key stands for, as `0` or `"0"`.
fn index_of(key: &Value) -> Option<usize> {
    match key {
        Value::Number(Number::Int(value)) => usize::try_from(*value).ok(),
        Value::String(text) => {
            super::value::array_index(text).and_then(|index| usize::try_from(index).ok())
        }
        _ => None,
    }
}

/// `object[key]`: `undefined` for a key that is not there.
///
/// Only the data itself is read: a list or a text has its items and `length`, and
/// nothing else, so no key reaches the inside of the engine, as `constructor`.
pub(crate) fn get(object: &Value, key: &Value) -> Result<Value> {
    if object.is_nullish() {
        return Err(format!(
            "Cannot read properties of {} (reading '{}')",
            object.to_js_string(),
            key.to_js_string()
        ));
    }

    let length = matches!(key, Value::String(name) if &**name == "length");

    Ok(match object {
        Value::String(text) | Value::Safe(text) => match index_of(key) {
            _ if length => Value::from(measure(text).0),
            Some(index) if measure(text).0 == text.len() => text
                .get(index..=index)
                .map_or(Value::Undefined, Value::string),
            Some(index) => methods::unit_of(text, index).map_or(Value::Undefined, Value::string),
            None => Value::Undefined,
        },
        Value::Array(items) => match index_of(key) {
            _ if length => Value::from(items.borrow().len()),
            Some(index) => items.borrow().get(index).cloned().unwrap_or_default(),
            None => Value::Undefined,
        },
        Value::Object(entries) => {
            let name = key.to_js_string();

            entries
                .borrow()
                .get(name.as_str())
                .cloned()
                .unwrap_or_default()
        }
        Value::Function(function) => match &**function {
            Function::Native { name, .. } if matches!(key, Value::String(key) if &**key == "name") => {
                Value::String(name.clone())
            }
            _ => Value::Undefined,
        },
        Value::Undefined | Value::Null | Value::Bool(_) | Value::Number(_) | Value::Promise(_) => {
            Value::Undefined
        }
    })
}

/// `object[key] = value`.
fn set(object: &Value, key: &Value, value: Value) -> Result<()> {
    match object {
        Value::Object(entries) => {
            entries
                .borrow_mut()
                .insert(key.to_js_string().into(), value);
        }
        Value::Array(items) => {
            let Some(index) = index_of(key) else {
                return Ok(());
            };
            let mut items = items.borrow_mut();

            // JavaScript keeps a far index without memory; a template refuses it.
            if index > items.len() + 10_000 {
                return Err("The index is too far from the end of the list".into());
            }

            if index >= items.len() {
                items.resize(index + 1, Value::Undefined);
            }

            items[index] = value;
        }
        Value::Undefined | Value::Null => {
            return Err(format!(
                "Cannot set properties of {} (setting '{}')",
                object.to_js_string(),
                key.to_js_string()
            ));
        }
        _ => {}
    }

    Ok(())
}

#[inline(never)]
fn assign(
    operator: Option<Binary>,
    target: &Target,
    value: &Expr,
    scope: &Scope,
    budget: &mut Budget,
) -> Result<Value> {
    match target {
        Target::Pattern(pattern) => {
            let value = match (operator, pattern) {
                (Some(operator), Pattern::Name(name)) => {
                    let right = eval(value, scope, budget)?;

                    binary(operator, &scope.get(name), &right, budget)?
                }
                _ => eval(value, scope, budget)?,
            };

            bind(pattern, value.clone(), scope, budget, Write::Assign)?;

            Ok(value)
        }
        Target::Member(object, key) => {
            let object = eval(object, scope, budget)?;
            let key = member_key(key, scope, budget)?;
            let value = match operator {
                Some(operator) => {
                    let right = eval(value, scope, budget)?;

                    binary(operator, &get(&object, &key)?, &right, budget)?
                }
                None => eval(value, scope, budget)?,
            };

            set(&object, &key, value.clone())?;

            Ok(value)
        }
    }
}

/// How [`bind`] gives a name its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Write {
    /// In the innermost frame, as `@let` and the parameters of a function.
    Define,
    /// Where the name lives, as `@assign`.
    Assign,
}

/// Give the names of a pattern their values, as `{ name, ...rest } = user` does.
pub(crate) fn bind(
    pattern: &Pattern,
    value: Value,
    scope: &Scope,
    budget: &mut Budget,
    write: Write,
) -> Result<()> {
    let put = |name: &Arc<str>, value: Value| match write {
        Write::Define => scope.define(name.clone(), value),
        Write::Assign => scope.assign(name.clone(), value),
    };

    match pattern {
        Pattern::Name(name) => put(name, value),
        Pattern::Default(pattern, default) => {
            let value = match value {
                Value::Undefined => eval(default, scope, budget)?,
                value => value,
            };

            bind(pattern, value, scope, budget, write)?;
        }
        Pattern::Object(pairs, rest) => {
            if value.is_nullish() {
                return Err(format!(
                    "Cannot destructure '{}' as it is {0}.",
                    value.to_js_string()
                ));
            }

            let mut used = Vec::with_capacity(pairs.len());

            for (key, pattern) in pairs {
                let key = property_key(key, scope, budget)?;
                let item = get(&value, &Value::String(key.clone()))?;

                used.push(key);
                bind(pattern, item, scope, budget, write)?;
            }

            if let Some(rest) = rest {
                let entries = match &value {
                    Value::Object(object) => ordered(&object.borrow())
                        .into_iter()
                        .filter(|(key, _)| !used.contains(key))
                        .collect(),
                    _ => IndexMap::new(),
                };

                put(rest, Value::object(entries));
            }
        }
        Pattern::Array(patterns, rest) => {
            let items = iterate(&value)?;

            for (index, pattern) in patterns.iter().enumerate() {
                if let Some(pattern) = pattern {
                    let item = items.get(index).cloned().unwrap_or_default();

                    bind(pattern, item, scope, budget, write)?;
                }
            }

            if let Some(rest) = rest {
                let others = items
                    .get(patterns.len()..)
                    .map(<[Value]>::to_vec)
                    .unwrap_or_default();

                put(rest, Value::array(others));
            }
        }
    }

    Ok(())
}

/// Call a function with its arguments.
pub(crate) fn call_function(
    function: &Function,
    arguments: Vec<Value>,
    budget: &mut Budget,
) -> Result<Value> {
    match function {
        Function::Native { call, .. } => {
            budget.charge(1)?;

            let value = call(arguments, budget)?;

            // A text past the limit stops here, before a next call makes it larger.
            if let Value::String(text) | Value::Safe(text) = &value {
                budget.text(text.len())?;
            }

            Ok(value)
        }
        Function::Arrow { arrow, scope } => {
            let scope = scope.child();
            let mut arguments = arguments.into_iter();

            for parameter in &arrow.parameters {
                let argument = arguments.next().unwrap_or_default();

                bind(parameter, argument, &scope, budget, Write::Define)?;
            }

            if let Some(rest) = &arrow.rest {
                scope.define(rest.clone(), Value::array(arguments.collect()));
            }

            eval(&arrow.body, &scope, budget)
        }
        Function::Part(part) => part.call(arguments, budget),
    }
}

/// An operator that reads both values.
pub(crate) fn binary(
    operator: Binary,
    left: &Value,
    right: &Value,
    budget: &mut Budget,
) -> Result<Value> {
    let float = |value: f64| Value::Number(Number::from_float(value));

    // Comparing two texts goes through them.
    if !matches!(operator, Binary::Add | Binary::In) {
        let length = |value: &Value| match value {
            Value::String(text) | Value::Safe(text) => text.len(),
            _ => 0,
        };

        budget.charge((length(left) + length(right)) / TEXT_STEP)?;
    }

    let integers = match (left, right) {
        (Value::Number(Number::Int(left)), Value::Number(Number::Int(right))) => {
            Some((*left, *right))
        }
        _ => None,
    };

    Ok(match operator {
        Binary::Add => {
            let (left, right) = (left.to_primitive(), right.to_primitive());

            if matches!(left, Value::String(_)) || matches!(right, Value::String(_)) {
                let (left, right) = (left.to_js_string(), right.to_js_string());

                budget.charge((left.len() + right.len()) / TEXT_STEP)?;
                budget.text(left.len() + right.len())?;

                Value::string(left + &right)
            } else {
                match integers.and_then(|(left, right)| left.checked_add(right)) {
                    Some(sum) => Value::from(sum),
                    None => float(left.to_number() + right.to_number()),
                }
            }
        }
        Binary::Subtract => match integers.and_then(|(left, right)| left.checked_sub(right)) {
            Some(difference) => Value::from(difference),
            None => float(left.to_number() - right.to_number()),
        },
        Binary::Multiply => {
            // `0 * -1` is `-0` in JavaScript, which only a float keeps.
            match integers.filter(|(left, right)| *left != 0 && *right != 0) {
                Some((left, right)) => left
                    .checked_mul(right)
                    .map_or_else(|| float(left as f64 * right as f64), Value::from),
                None => float(left.to_number() * right.to_number()),
            }
        }
        Binary::Divide => float(left.to_number() / right.to_number()),
        Binary::Remainder => float(left.to_number() % right.to_number()),
        Binary::Power => float(left.to_number().powf(right.to_number())),
        Binary::LooseEqual => Value::Bool(left.loose_equals(right)),
        Binary::LooseNotEqual => Value::Bool(!left.loose_equals(right)),
        Binary::StrictEqual => Value::Bool(left.strict_equals(right)),
        Binary::StrictNotEqual => Value::Bool(!left.strict_equals(right)),
        Binary::Less => Value::Bool(compare(left, right).is_some_and(|order| order.is_lt())),
        Binary::LessEqual => Value::Bool(compare(left, right).is_some_and(|order| order.is_le())),
        Binary::Greater => Value::Bool(compare(left, right).is_some_and(|order| order.is_gt())),
        Binary::GreaterEqual => {
            Value::Bool(compare(left, right).is_some_and(|order| order.is_ge()))
        }
        Binary::In => {
            let key = left.to_js_string();

            Value::Bool(match right {
                Value::Object(entries) => entries.borrow().contains_key(key.as_str()),
                Value::Array(items) => {
                    key == "length"
                        || index_of(left).is_some_and(|index| index < items.borrow().len())
                }
                other => {
                    return Err(format!(
                        "Cannot use 'in' operator to search for '{key}' in {}",
                        other.to_js_string()
                    ));
                }
            })
        }
    })
}

/// The order of two values for `<`: texts by their UTF-16 units, the rest as numbers.
/// `None` when one is `NaN`.
pub(crate) fn compare(left: &Value, right: &Value) -> Option<std::cmp::Ordering> {
    let (left, right) = (left.to_primitive(), right.to_primitive());

    if let (Value::String(left), Value::String(right)) = (&left, &right) {
        return Some(left.encode_utf16().cmp(right.encode_utf16()));
    }

    if let (Value::Number(Number::Int(left)), Value::Number(Number::Int(right))) = (&left, &right) {
        return Some(left.cmp(right));
    }

    left.to_number().partial_cmp(&right.to_number())
}
