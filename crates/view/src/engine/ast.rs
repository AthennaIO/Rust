//! The tree of an expression of a template, as `user.name ?? 'guest'`.
//!
//! A chain as `a + b + c` or `user.address.city` is one node with a list of steps, not
//! a node inside a node: running and dropping it never goes deep in the stack.

use std::sync::Arc;

/// An expression of a template.
#[derive(Debug, Clone)]
pub(crate) enum Expr {
    /// `undefined`.
    Undefined,
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number literal.
    Number(f64),
    /// A text literal.
    String(Arc<str>),
    /// A template string, as `` `Hello ${name}` ``: one text more than expressions.
    Template(Vec<Arc<str>>, Vec<Expr>),
    /// A name, as `user`.
    Identifier(Arc<str>),
    /// A list literal, as `[1, ...rest]`.
    Array(Vec<Item>),
    /// An object literal, as `{ name, age: 30, ...rest }`.
    Object(Vec<Property>),
    /// A value and the members and calls after it, as `user.name.trim()`.
    Path(Box<Expr>, Vec<Step>),
    /// `!a`, `-a`, `+a`, `typeof a` and `void a`.
    Unary(Unary, Box<Expr>),
    /// A value and the operators after it, run from left to right, as `a + b - c`.
    Fold(Box<Expr>, Vec<(Operator, Expr)>),
    /// `test ? yes : no`.
    Conditional(Box<Expr>, Box<Expr>, Box<Expr>),
    /// An arrow function, as `item => item.name`.
    Arrow(Arc<Arrow>),
    /// `target = value`, and `+=` and the others.
    Assign(Option<Binary>, Box<Target>, Box<Expr>),
    /// `a, b`: the value of the last one.
    Sequence(Vec<Expr>),
}

/// A member or a call after a value.
#[derive(Debug, Clone)]
pub(crate) enum Step {
    /// `.key`, `[key]`, `?.key` or `?.[key]`.
    Member {
        /// The key.
        key: Key,
        /// Written with `?.`: a `null` or `undefined` before it ends the path.
        optional: bool,
    },
    /// `(arguments)` or `?.(arguments)`.
    Call {
        /// The arguments.
        arguments: Vec<Item>,
        /// Written with `?.`.
        optional: bool,
    },
}

impl Step {
    /// The step was written with `?.`.
    pub(crate) fn optional(&self) -> bool {
        match self {
            Step::Member { optional, .. } | Step::Call { optional, .. } => *optional,
        }
    }
}

/// The key of a member: a name or an expression in `[]`.
#[derive(Debug, Clone)]
pub(crate) enum Key {
    /// `object.name`.
    Name(Arc<str>),
    /// `object[expression]`.
    Computed(Box<Expr>),
}

/// An item of a list or an argument of a call, which may be spread with `...`.
#[derive(Debug, Clone)]
pub(crate) enum Item {
    /// One value.
    Single(Expr),
    /// `...list`.
    Spread(Expr),
}

/// A property of an object literal.
#[derive(Debug, Clone)]
pub(crate) enum Property {
    /// `key: value`, or `key` alone.
    Pair(PropertyKey, Expr),
    /// `...object`.
    Spread(Expr),
}

/// The key of a property of an object literal or of a pattern.
#[derive(Debug, Clone)]
pub(crate) enum PropertyKey {
    /// A name or a text, as `name` or `'full-name'`.
    Static(Arc<str>),
    /// `[expression]`.
    Computed(Expr),
}

/// An operator of one value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unary {
    /// `!`.
    Not,
    /// `-`.
    Minus,
    /// `+`.
    Plus,
    /// `typeof`.
    TypeOf,
    /// `void`.
    Void,
    /// `await`. The values of a template are never promises, so it gives the value itself.
    Await,
}

/// An operator between two values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Operator {
    /// An operator that reads both values.
    Binary(Binary),
    /// An operator that may not read the second value.
    Logical(Logical),
}

/// An operator that reads both values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Binary {
    /// `+`.
    Add,
    /// `-`.
    Subtract,
    /// `*`.
    Multiply,
    /// `/`.
    Divide,
    /// `%`.
    Remainder,
    /// `**`.
    Power,
    /// `==`.
    LooseEqual,
    /// `!=`.
    LooseNotEqual,
    /// `===`.
    StrictEqual,
    /// `!==`.
    StrictNotEqual,
    /// `<`.
    Less,
    /// `<=`.
    LessEqual,
    /// `>`.
    Greater,
    /// `>=`.
    GreaterEqual,
    /// `in`.
    In,
}

/// An operator that may not read the second value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Logical {
    /// `&&`.
    And,
    /// `||`.
    Or,
    /// `??`.
    Nullish,
}

/// An arrow function: its parameters and the expression it returns.
#[derive(Debug)]
pub(crate) struct Arrow {
    /// The parameters, which may destructure.
    pub(crate) parameters: Vec<Pattern>,
    /// The name of `...rest`, which receives the other arguments.
    pub(crate) rest: Option<Arc<str>>,
    /// The expression it returns.
    pub(crate) body: Expr,
}

/// What receives a value: a name, or a destructuring as `{ name, ...rest }`.
#[derive(Debug, Clone)]
pub(crate) enum Pattern {
    /// A name.
    Name(Arc<str>),
    /// `{ key, key: pattern, key = default, ...rest }`.
    Object(Vec<(PropertyKey, Pattern)>, Option<Arc<str>>),
    /// `[first, , third, ...rest]`: `None` is a hole.
    Array(Vec<Option<Pattern>>, Option<Arc<str>>),
    /// `pattern = default`, used when the value is `undefined`.
    Default(Box<Pattern>, Box<Expr>),
}

/// The left side of `=`: a pattern, or a member as `user.name`.
#[derive(Debug, Clone)]
pub(crate) enum Target {
    /// A name or a destructuring.
    Pattern(Pattern),
    /// `object.key` or `object[key]`.
    Member(Expr, Key),
}
