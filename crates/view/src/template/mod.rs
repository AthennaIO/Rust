//! A template read into a tree of nodes, ready to render many times: the text, the
//! mustaches and the tags of Edge.
//!
//! Reading a template finds every mistake of its syntax and of its JavaScript at once;
//! rendering it only runs it.

mod render;

use std::cell::Cell;
use std::fmt;
use std::sync::Arc;

use crate::engine::ast::{Expr, Operator, Pattern, Step, Target, Unary};
use crate::engine::parser::{SyntaxError, parse_awaiting};
use crate::engine::stack::{self, Stack};
use crate::engine::value::Value;
use crate::lexer::{
    LexerError, MustacheKind, MustacheToken, TagDefinition, TagKind, TagToken, Token, Tokenizer,
    TokenizerOptions,
};
use crate::tag::{AnyTag, TagOrigin, TagSet};

pub(crate) use render::{PartialError, Partials, render};

/// A mistake found while reading or rendering a template, with where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TemplateError {
    /// What is wrong, as `Cannot read properties of undefined (reading 'name')`.
    pub(crate) message: String,
    /// The name of the template, as `emails/welcome.edge`.
    pub(crate) filename: Arc<str>,
    /// The line, from 1.
    pub(crate) line: usize,
    /// The column, from 0.
    pub(crate) column: usize,
}

/// Where a node was written: its line from 1 and its column from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) struct At {
    pub(crate) line: usize,
    pub(crate) column: usize,
}

/// A template, read once and rendered many times. It is shared among threads.
#[derive(Debug)]
pub(crate) struct Template {
    /// The name of the template, as `emails/welcome.edge`.
    pub(crate) filename: Arc<str>,
    /// What it writes.
    pub(crate) nodes: Vec<Node>,
    /// Where its first `await` is: a render with `.sync()` refuses it, as Edge does.
    pub(crate) awaits: Option<At>,
    /// The version of the set of tags it was read with.
    pub(crate) tags: u64,
}

/// A piece of a template.
#[derive(Debug)]
pub(crate) enum Node {
    /// Text written as it is.
    Text(Arc<str>),
    /// `{{ expression }}`, escaped, or `{{{ expression }}}`.
    Output {
        /// The expression.
        expr: Expr,
        /// Written with `{{ }}`: the text is escaped for HTML.
        escape: bool,
        /// Where it was written.
        at: At,
    },
    /// `@if`, `@elseif`, `@else` and `@unless`.
    If {
        /// The tests and what each one writes, in order.
        branches: Vec<Branch>,
        /// What `@else` writes.
        otherwise: Option<Vec<Node>>,
    },
    /// `@each((item, index) in list)`, with its `@else` for an empty list.
    Each {
        /// The name of the item.
        item: Arc<str>,
        /// The name of the index, or of the key of an object.
        index: Option<Arc<str>>,
        /// The list.
        list: Expr,
        /// What each item writes.
        body: Vec<Node>,
        /// What `@else` writes when the list is empty.
        otherwise: Option<Vec<Node>>,
        /// The `@else` is a component or a tag of the application: as Edge, it and what
        /// follows it are written once after the items, when there are any.
        after: bool,
        /// Where it was written.
        at: At,
    },
    /// `@let(name = value)`: a name for the rest of the block.
    Let {
        /// The name, or a destructuring.
        pattern: Pattern,
        /// The value.
        value: Expr,
        /// Where it was written.
        at: At,
    },
    /// `@include(name)` and `@includeIf(test, name)`: write another template, which sees the
    /// state and a copy of the names of the block.
    Include {
        /// The test of `@includeIf`.
        test: Option<Expr>,
        /// The name of the template.
        name: Expr,
        /// Where it was written.
        at: At,
    },
    /// `@assign(name = value)`, `@eval(expression)`: run an expression and write nothing.
    Run {
        /// The expression.
        expr: Expr,
        /// Where it was written.
        at: At,
    },
    /// `@component(name, props)`, and `@!component(name, props)` without children.
    Component(Box<Component>),
    /// `@inject(object)`: give values to the slots of the component, in `$context`.
    Inject {
        /// The values.
        value: Expr,
        /// Where it was written.
        at: At,
    },
    /// `@newError(message, filename, line, column)`: stop the render with an error there.
    NewError {
        /// The message.
        message: Expr,
        /// The file, the line and the column of the error, the ones of the tag when missing.
        place: [Option<Expr>; 3],
        /// Where it was written.
        at: At,
    },
    /// `@stack(name)`: where what is pushed to the stack is written.
    Stack {
        /// The name of the stack.
        name: Expr,
        /// Where it was written.
        at: At,
    },
    /// `@pushTo(name)` and `@pushOnceTo(name)`: write to a stack.
    Push {
        /// The name of the stack.
        name: Expr,
        /// What it writes.
        body: Vec<Node>,
        /// `@pushOnceTo`: only its first render goes to the stack.
        once: bool,
        /// Where it was written.
        at: At,
    },
    /// A tag of the application.
    Tag(Box<AppTag>),
}

/// A tag of the application, as `@reverse('abc')`.
pub(crate) struct AppTag {
    /// Its name, as `reverse`.
    pub(crate) name: Arc<str>,
    /// What renders it.
    pub(crate) tag: Arc<dyn AnyTag>,
    /// Its arguments.
    pub(crate) arguments: Vec<Expr>,
    /// Its children, for a block tag.
    pub(crate) body: Option<Arc<[Node]>>,
    /// Where it was written.
    pub(crate) at: At,
}

impl fmt::Debug for AppTag {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AppTag")
            .field("name", &self.name)
            .field("arguments", &self.arguments)
            .field("body", &self.body)
            .field("at", &self.at)
            .finish_non_exhaustive()
    }
}

/// `@component(name, props)` with its slots.
#[derive(Debug)]
pub(crate) struct Component {
    /// The name of the template of the component.
    pub(crate) name: Expr,
    /// Its props, an object.
    pub(crate) props: Option<Expr>,
    /// Its slots, `main` first unless a `@slot('main')` writes it.
    pub(crate) slots: Vec<Slot>,
    /// Where it was written.
    pub(crate) at: At,
}

/// A slot of a component: a part of the template that writes it, that the component
/// writes with `$slots.name()`.
#[derive(Debug)]
pub(crate) struct Slot {
    /// The name of the slot.
    pub(crate) name: Arc<str>,
    /// The name of the argument of `$slots.name(argument)`, as `user` in
    /// `@slot('row', user)`.
    pub(crate) parameter: Option<Arc<str>>,
    /// What it writes. `None` when it has nothing, where it gives an empty text, even in a
    /// render with `.await`, as Edge does.
    pub(crate) body: Option<Arc<[Node]>>,
}

/// The tokens of a slot while the children of a component are read.
struct SlotTokens {
    name: Arc<str>,
    parameter: Option<Arc<str>>,
    tokens: Vec<Token>,
}

/// A test of `@if` and what it writes.
#[derive(Debug)]
pub(crate) struct Branch {
    /// The test.
    pub(crate) test: Expr,
    /// What it writes when the test is true.
    pub(crate) body: Vec<Node>,
    /// Where it was written.
    pub(crate) at: At,
}

/// Read a template with the tags of Edge alone.
#[cfg(test)]
pub(crate) fn compile(source: &str, filename: &str) -> Result<Template, TemplateError> {
    compile_with(source, filename, TagSet::built_in())
}

/// Read a template with a set of tags: the ones of Edge and of the application, and the
/// components written as tags.
pub(crate) fn compile_with(
    source: &str,
    filename: &str,
    tags: &TagSet,
) -> Result<Template, TemplateError> {
    let _stack = Stack::measure();
    let filename: Arc<str> = filename.into();
    // As Edge, a component is a block that takes arguments, unless a tag has its name.
    let options = TokenizerOptions::new(filename.as_ref()).with_claim_tag(|name| {
        tags.is_component(name).then_some(TagDefinition {
            block: true,
            seekable: true,
            no_new_line: false,
        })
    });
    let tokens = Tokenizer::new(source, tags.lexer(), options)
        .tokenize()
        .map_err(|error| lexer_error(&error, &filename))?;
    let compiler = Compiler {
        filename: filename.clone(),
        awaits: Cell::new(None),
        tags,
    };
    let nodes = compiler.nodes(tokens)?;

    Ok(Template {
        filename,
        nodes,
        awaits: compiler.awaits.get(),
        tags: tags.version,
    })
}

fn lexer_error(error: &LexerError, filename: &Arc<str>) -> TemplateError {
    TemplateError {
        message: error.to_string(),
        filename: filename.clone(),
        line: error.line(),
        column: error.col(),
    }
}

/// The branches of `@if`, each with its test, its tokens and where it starts, and the
/// tokens of its `@else`.
type Branches = (Vec<(Expr, Vec<Token>, At)>, Option<Vec<Token>>);

/// What `@each` reads before its children.
struct Loop {
    item: Arc<str>,
    index: Option<Arc<str>>,
    list: Expr,
    body: Vec<Token>,
    otherwise: Option<Vec<Token>>,
    /// The `@else` is not the one of Edge.
    after: bool,
}

/// Reads tokens into nodes.
struct Compiler<'t> {
    filename: Arc<str>,
    /// Where the first `await` is.
    awaits: Cell<Option<At>>,
    /// The tags it reads.
    tags: &'t TagSet,
}

impl Compiler<'_> {
    fn error(&self, message: impl Into<String>, at: At) -> TemplateError {
        TemplateError {
            message: message.into(),
            filename: self.filename.clone(),
            line: at.line,
            column: at.column,
        }
    }

    /// Read the JavaScript of a mustache or a tag that starts at `at`.
    fn expression(&self, source: &str, at: At) -> Result<Expr, TemplateError> {
        let (expr, awaits) =
            parse_awaiting(source).map_err(|error| self.syntax_error(source, &error, at))?;

        if awaits && self.awaits.get().is_none() {
            self.awaits.set(Some(at));
        }

        Ok(expr)
    }

    /// The error of the JavaScript, at its line and column in the template.
    fn syntax_error(&self, source: &str, error: &SyntaxError, at: At) -> TemplateError {
        let before: Vec<char> = source.chars().take(error.offset).collect();
        let lines = before.iter().filter(|char| **char == '\n').count();
        let column = match before.iter().rposition(|char| *char == '\n') {
            Some(newline) => before.len() - newline - 1,
            None => at.column + before.len(),
        };

        self.error(
            error.message.clone(),
            At {
                line: at.line + lines,
                column,
            },
        )
    }

    /// The nodes of a list of tokens. Each kind of token has a function of its own, so a
    /// block inside another takes little of the stack.
    fn nodes(&self, tokens: Vec<Token>) -> Result<Vec<Node>, TemplateError> {
        let mut nodes = Vec::new();
        let mut text = String::new();

        for token in tokens {
            match token {
                Token::Raw(raw) => text.push_str(&raw.value),
                Token::NewLine(_) => text.push('\n'),
                Token::Comment(_) => {}
                Token::Mustache(mustache) if mustache.kind.is_escaped() => {
                    escaped_mustache(&mut text, &mustache);
                }
                Token::Mustache(mustache) => {
                    let node = self.mustache(&mustache)?;

                    flush(&mut nodes, &mut text);
                    nodes.push(node);
                }
                Token::Tag(tag) if tag.kind == TagKind::EscapedTag => {
                    self.escaped_tag(tag, &mut nodes, &mut text)?;
                }
                Token::Tag(tag) => {
                    flush(&mut nodes, &mut text);
                    nodes.push(self.tag(tag)?);
                }
            }
        }

        flush(&mut nodes, &mut text);

        Ok(nodes)
    }

    /// `{{ expression }}` and `{{{ expression }}}`.
    #[inline(never)]
    fn mustache(&self, mustache: &MustacheToken) -> Result<Node, TemplateError> {
        let at = At {
            line: mustache.loc.start.line,
            column: mustache.loc.start.col,
        };

        Ok(Node::Output {
            expr: self.expression(&mustache.properties.js_arg, at)?,
            escape: mustache.kind == MustacheKind::Mustache,
            at,
        })
    }

    /// As Edge: `@@if(x)` writes `@if(x)`, its children, and `@endif`.
    #[inline(never)]
    fn escaped_tag(
        &self,
        tag: TagToken,
        nodes: &mut Vec<Node>,
        text: &mut String,
    ) -> Result<(), TemplateError> {
        if stack::exhausted() {
            let at = At {
                line: tag.loc.start.line,
                column: tag.loc.start.col,
            };

            return Err(self.error("Maximum call stack size exceeded", at));
        }

        let name = tag.properties.name;

        text.push('@');
        text.push_str(&name);
        text.push('(');
        text.extend(tag.properties.js_arg.split('\n'));
        text.push(')');

        flush(nodes, text);
        nodes.extend(self.nodes(tag.children)?);

        text.push_str("@end");
        text.push_str(&name);

        Ok(())
    }

    /// A tag. The blocks read the blocks inside them, so the path from one block to the
    /// next keeps little on the stack: what a tag reads only once is in functions of its own.
    #[inline(never)]
    fn tag(&self, tag: TagToken) -> Result<Node, TemplateError> {
        let at = At {
            line: tag.loc.start.line,
            column: tag.loc.start.col,
        };

        let name = tag.properties.name.as_str();

        // As Edge, a component written as a tag wins over every tag, even one of Edge.
        if let Some(path) = self.tags.component(name) {
            if stack::exhausted() {
                return Err(self.error("Maximum call stack size exceeded", at));
            }

            return self.component_tag(tag, path, at);
        }

        if let Some(TagOrigin::App(app)) = self.tags.kind(name) {
            if app.definition().block && stack::exhausted() {
                return Err(self.error("Maximum call stack size exceeded", at));
            }

            return self.app_tag(tag, app.clone(), at);
        }

        match name {
            // The stack a block may take is the one of the render that reads the template.
            "if" | "unless" | "each" | "component" | "pushTo" | "pushOnceTo"
                if stack::exhausted() =>
            {
                Err(self.error("Maximum call stack size exceeded", at))
            }
            "if" | "unless" => self.condition(tag, at),
            "each" => self.each(tag, at),
            "component" => self.component(tag, at),
            "pushTo" | "pushOnceTo" => self.push(tag, at),
            _ => self.statement(&tag, at),
        }
    }

    /// A tag without children, as `@let` or `@include`.
    #[inline(never)]
    fn statement(&self, tag: &TagToken, at: At) -> Result<Node, TemplateError> {
        let argument = tag.properties.js_arg.as_str();

        match tag.properties.name.as_str() {
            "let" => self.define(argument, at),
            "assign" => self.assign(argument, at),
            "eval" => self.eval(argument, at),
            "include" => self.include(argument, at),
            "includeIf" => self.include_if(argument, at),
            "inject" => self.inject(argument, at),
            "newError" => self.new_error(argument, at),
            "stack" => self.stack(argument, at),
            other => Err(self.misplaced(other, at)),
        }
    }

    /// `@let(name = value)`.
    #[inline(never)]
    fn define(&self, argument: &str, at: At) -> Result<Node, TemplateError> {
        match self.expression(argument, at)? {
            Expr::Assign(None, target, value) => match *target {
                Target::Pattern(pattern) => Ok(Node::Let {
                    pattern,
                    value: *value,
                    at,
                }),
                Target::Member(..) => Err(self.error("Invalid variable name for the @let tag", at)),
            },
            _ => Err(self.error("Invalid expression for the @let tag", at)),
        }
    }

    /// `@assign(name = value)`.
    #[inline(never)]
    fn assign(&self, argument: &str, at: At) -> Result<Node, TemplateError> {
        match self.expression(argument, at)? {
            expr @ Expr::Assign(..) => Ok(Node::Run { expr, at }),
            _ => Err(self.error("Invalid expression for the @assign tag", at)),
        }
    }

    /// `@eval(expression)`.
    #[inline(never)]
    fn eval(&self, argument: &str, at: At) -> Result<Node, TemplateError> {
        Ok(Node::Run {
            expr: self.expression(argument, at)?,
            at,
        })
    }

    /// `@include(name)`.
    #[inline(never)]
    fn include(&self, argument: &str, at: At) -> Result<Node, TemplateError> {
        let name = self.expression(argument, at)?;

        if !includable(&name) {
            return Err(self.error(
                format!(
                    "\"{}\" is not a valid argument type for the @include tag",
                    argument.trim()
                ),
                at,
            ));
        }

        Ok(Node::Include {
            test: None,
            name,
            at,
        })
    }

    /// `@includeIf(test, name)`.
    #[inline(never)]
    fn include_if(&self, argument: &str, at: At) -> Result<Node, TemplateError> {
        let Expr::Sequence(arguments) = self.expression(argument, at)? else {
            return Err(self.error(
                format!(
                    "\"{}\" is not a valid argument type for the @includeIf tag",
                    argument.trim()
                ),
                at,
            ));
        };
        let Ok([test, name]) = <[Expr; 2]>::try_from(arguments) else {
            return Err(self.error("@includeIf expects a total of 2 arguments", at));
        };

        if !includable(&name) {
            return Err(self.error(
                format!(
                    "\"{}\" is not a valid 2nd argument type for the @includeIf tag",
                    describe(&name)
                ),
                at,
            ));
        }

        Ok(Node::Include {
            test: Some(test),
            name,
            at,
        })
    }

    /// A tag where it cannot be, or one that does not exist yet.
    #[cold]
    #[inline(never)]
    fn misplaced(&self, name: &str, at: At) -> TemplateError {
        match name {
            "elseif" | "else" => {
                self.error(format!("@{name} must be inside @if, @unless or @each"), at)
            }
            "slot" => self.error(
                "@slot tag must appear as top level tag inside the @component tag",
                at,
            ),
            other => self.error(format!("The tag @{other} is not supported yet"), at),
        }
    }

    /// `@if` and `@unless`, with their `@elseif` and `@else`.
    #[inline(never)]
    fn condition(&self, tag: TagToken, at: At) -> Result<Node, TemplateError> {
        let (parts, otherwise) = self.branches(tag, at)?;
        let mut branches = Vec::with_capacity(parts.len());

        for (test, tokens, at) in parts {
            branches.push(Branch {
                test,
                body: self.nodes(tokens)?,
                at,
            });
        }

        let otherwise = match otherwise {
            Some(tokens) => Some(self.nodes(tokens)?),
            None => None,
        };

        Ok(Node::If {
            branches,
            otherwise,
        })
    }

    /// The tests of `@if`, `@elseif` and `@unless`, with the tokens of each branch and of
    /// the `@else`.
    #[inline(never)]
    fn branches(&self, tag: TagToken, at: At) -> Result<Branches, TemplateError> {
        let name = tag.properties.name.clone();
        let mut test = self.test(&tag.properties.js_arg, &name, at)?;

        if name == "unless" {
            test = Expr::Unary(Unary::Not, Box::new(test));
        }

        let mut branches = Vec::new();
        let mut otherwise: Option<Vec<Token>> = None;
        let mut current = (test, Vec::new(), at);

        for child in tag.children {
            let Token::Tag(inner) = &child else {
                match &mut otherwise {
                    Some(tokens) => tokens.push(child),
                    None => current.1.push(child),
                }
                continue;
            };

            let inner_at = At {
                line: inner.loc.start.line,
                column: inner.loc.start.col,
            };

            match (inner.kind, inner.properties.name.as_str()) {
                (TagKind::Tag, "elseif") if self.built_in("elseif") => {
                    if otherwise.is_some() {
                        return Err(self.error("@elseif cannot come after @else", inner_at));
                    }

                    let test = self.test(&inner.properties.js_arg, "elseif", inner_at)?;

                    branches.push(std::mem::replace(
                        &mut current,
                        (test, Vec::new(), inner_at),
                    ));
                }
                (TagKind::Tag, "else") if self.built_in("else") => {
                    if otherwise.is_some() {
                        return Err(self.error("@else cannot come after @else", inner_at));
                    }

                    otherwise = Some(Vec::new());
                }
                _ => match &mut otherwise {
                    Some(tokens) => tokens.push(child),
                    None => current.1.push(child),
                },
            }
        }

        branches.push(current);

        Ok((branches, otherwise))
    }

    /// The test of `@if`, `@elseif` and `@unless`, which cannot be a sequence.
    fn test(&self, argument: &str, name: &str, at: At) -> Result<Expr, TemplateError> {
        let test = self.expression(argument, at)?;

        if matches!(test, Expr::Sequence(_)) {
            return Err(self.error(
                format!(
                    "\"{}\" is not a valid argument type for the @{name} tag",
                    argument.trim()
                ),
                at,
            ));
        }

        Ok(test)
    }

    /// `@each(item in list)` and `@each((item, index) in list)`, with its `@else`.
    #[inline(never)]
    fn each(&self, tag: TagToken, at: At) -> Result<Node, TemplateError> {
        let parts = self.loop_parts(tag, at)?;
        let otherwise = match parts.otherwise {
            Some(tokens) => Some(self.nodes(tokens)?),
            None => None,
        };

        Ok(Node::Each {
            item: parts.item,
            index: parts.index,
            list: parts.list,
            body: self.nodes(parts.body)?,
            otherwise,
            after: parts.after,
            at,
        })
    }

    /// What `@each` reads, with the tokens of its body and of its `@else`.
    #[inline(never)]
    fn loop_parts(&self, tag: TagToken, at: At) -> Result<Loop, TemplateError> {
        let argument = tag.properties.js_arg.as_str();
        let invalid = || {
            self.error(
                format!(
                    "\"{}\" is not valid expression for the @each tag",
                    argument.trim()
                ),
                at,
            )
        };

        let Expr::Fold(left, mut steps) = self.expression(argument, at)? else {
            return Err(invalid());
        };

        let list = match steps.pop() {
            Some((Operator::Binary(crate::engine::ast::Binary::In), list)) if steps.is_empty() => {
                list
            }
            _ => return Err(invalid()),
        };

        let (item, index) = match *left {
            Expr::Identifier(item) => (item, None),
            Expr::Sequence(names) => match <[Expr; 2]>::try_from(names) {
                Ok([Expr::Identifier(item), Expr::Identifier(index)]) => (item, Some(index)),
                _ => return Err(self.error("The item and the index of @each must be names", at)),
            },
            other => {
                return Err(self.error(
                    format!(
                        "invalid left hand side \"{}\" expression for the @each tag",
                        describe(&other)
                    ),
                    at,
                ));
            }
        };

        let mut body = Vec::new();
        let mut otherwise: Option<Vec<Token>> = None;
        let mut after = false;

        for child in tag.children {
            match (&child, &mut otherwise) {
                // As Edge, the children split at the first `@else`, even one that is not
                // the tag of Edge, which is written with what follows it.
                (Token::Tag(inner), None)
                    if inner.kind == TagKind::Tag && inner.properties.name == "else" =>
                {
                    after = !self.built_in("else");
                    otherwise = Some(match after {
                        true => vec![child],
                        false => Vec::new(),
                    });
                }
                (Token::Tag(inner), Some(_))
                    if inner.kind == TagKind::Tag
                        && matches!(inner.properties.name.as_str(), "else" | "elseif")
                        && self.built_in(&inner.properties.name) =>
                {
                    let at = At {
                        line: inner.loc.start.line,
                        column: inner.loc.start.col,
                    };

                    return Err(self.error(
                        format!(
                            "@{} cannot come after the @else of @each",
                            inner.properties.name
                        ),
                        at,
                    ));
                }
                (_, Some(tokens)) => tokens.push(child),
                (_, None) => body.push(child),
            }
        }

        Ok(Loop {
            item,
            index,
            list,
            body,
            otherwise,
            after,
        })
    }
}

impl Compiler<'_> {
    /// `@component(name, props)`, with its slots.
    #[inline(never)]
    fn component(&self, tag: TagToken, at: At) -> Result<Node, TemplateError> {
        let argument = tag.properties.js_arg.as_str();
        let expr = self.expression(argument, at)?;

        if !matches!(expr, Expr::Sequence(_)) && !includable(&expr) {
            return Err(self.error(
                format!(
                    "\"{}\" is not a valid argument type for the @component tag",
                    argument.trim()
                ),
                at,
            ));
        }

        // A third argument and the ones after it are left out, as Edge does.
        let (name, props) = match expr {
            Expr::Sequence(items) => {
                let mut items = items.into_iter();

                (items.next().unwrap_or(Expr::Undefined), items.next())
            }
            other => (other, None),
        };

        if !includable(&name) {
            return Err(self.error(
                format!(
                    "\"{}\" is not a valid argument for component name",
                    argument.trim()
                ),
                at,
            ));
        }

        self.component_node(name, props, tag.children, at)
    }

    /// A component written as a tag, as `@!button({ text: 'Save' })`: `@component` with
    /// the name of its template first.
    #[inline(never)]
    fn component_tag(&self, tag: TagToken, path: String, at: At) -> Result<Node, TemplateError> {
        let argument = tag.properties.js_arg.as_str();
        let props = match argument.trim() {
            "" => None,
            _ => match self.expression(argument, at)? {
                Expr::Sequence(items) => items.into_iter().next(),
                other => Some(other),
            },
        };

        self.component_node(Expr::String(path.into()), props, tag.children, at)
    }

    /// A tag of the application, with its arguments and, for a block, its children.
    #[inline(never)]
    fn app_tag(&self, tag: TagToken, app: Arc<dyn AnyTag>, at: At) -> Result<Node, TemplateError> {
        let argument = tag.properties.js_arg.as_str();
        let arguments = match argument.trim() {
            "" => Vec::new(),
            _ => match self.expression(argument, at)? {
                Expr::Sequence(items) => items,
                other => vec![other],
            },
        };
        let body = match app.definition().block {
            true => Some(self.nodes(tag.children)?.into()),
            false => None,
        };

        Ok(Node::Tag(Box::new(AppTag {
            name: tag.properties.name.as_str().into(),
            tag: app,
            arguments,
            body,
            at,
        })))
    }

    /// Whether a name is the tag of Edge, not replaced by the application or a component.
    fn built_in(&self, name: &str) -> bool {
        matches!(self.tags.kind(name), Some(TagOrigin::BuiltIn(_))) && !self.tags.is_component(name)
    }

    /// The node of a component, with its slots read from its children.
    fn component_node(
        &self,
        name: Expr,
        props: Option<Expr>,
        children: Vec<Token>,
        at: At,
    ) -> Result<Node, TemplateError> {
        let (named, main) = self.slot_tokens(children)?;
        let mut slots = Vec::with_capacity(named.len() + 1);
        // As Edge, the children outside the slots are read even when `@slot('main')` wins.
        let main = self.slot(main)?;

        if !named.iter().any(|slot| &*slot.name == "main") {
            slots.push(Slot {
                name: "main".into(),
                parameter: None,
                body: main,
            });
        }

        for slot in named {
            slots.push(Slot {
                name: slot.name,
                parameter: slot.parameter,
                body: self.slot(slot.tokens)?,
            });
        }

        Ok(Node::Component(Box::new(Component {
            name,
            props,
            slots,
            at,
        })))
    }

    /// What a slot writes, `None` when it has no token that writes.
    fn slot(&self, tokens: Vec<Token>) -> Result<Option<Arc<[Node]>>, TemplateError> {
        if tokens
            .iter()
            .all(|token| matches!(token, Token::Comment(_)))
        {
            return Ok(None);
        }

        Ok(Some(self.nodes(tokens)?.into()))
    }

    /// The tokens of the `@slot` tags of a component, in the order of their names, and the
    /// tokens of the rest, the main slot. As Edge, a line break that comes before anything
    /// of the main slot is left out, and two slots of the same name write one after the
    /// other.
    #[inline(never)]
    fn slot_tokens(
        &self,
        children: Vec<Token>,
    ) -> Result<(Vec<SlotTokens>, Vec<Token>), TemplateError> {
        let mut named: Vec<SlotTokens> = Vec::new();
        let mut main = Vec::new();

        for child in children {
            let Token::Tag(tag) = child else {
                // A comment writes nothing, so the main slot is still empty after it.
                let empty = main.iter().all(|token| matches!(token, Token::Comment(_)));

                if !(empty && matches!(child, Token::NewLine(_))) {
                    main.push(child);
                }

                continue;
            };

            if tag.kind != TagKind::Tag || tag.properties.name != "slot" {
                main.push(Token::Tag(tag));
                continue;
            }

            let at = At {
                line: tag.loc.start.line,
                column: tag.loc.start.col,
            };
            let (name, parameter) = self.slot_name(&tag.properties.js_arg, at)?;

            match named.iter_mut().find(|slot| slot.name == name) {
                Some(slot) => slot.tokens.extend(tag.children),
                None => named.push(SlotTokens {
                    name,
                    parameter,
                    tokens: tag.children,
                }),
            }
        }

        Ok((named, main))
    }

    /// The name of `@slot(name)` and of the argument of `@slot(name, argument)`.
    fn slot_name(
        &self,
        argument: &str,
        at: At,
    ) -> Result<(Arc<str>, Option<Arc<str>>), TemplateError> {
        let literal = |expr: &Expr| -> Option<Arc<str>> {
            match expr {
                Expr::String(text) => Some(text.clone()),
                Expr::Number(number) => Some(Value::number(*number).to_js_string().into()),
                Expr::Bool(value) => Some(value.to_string().into()),
                Expr::Null => Some("null".into()),
                _ => None,
            }
        };

        match self.expression(argument, at)? {
            expr if literal(&expr).is_some() => Ok((literal(&expr).unwrap_or_default(), None)),
            Expr::Sequence(items) => {
                let Some(name) = items.first().and_then(literal) else {
                    return Err(self.error("slot name must be a valid string literal", at));
                };

                if items.len() > 2 {
                    return Err(self.error("maximum of 2 arguments are allowed for @slot tag", at));
                }

                match items.get(1) {
                    Some(Expr::Identifier(parameter)) => Ok((name, Some(parameter.clone()))),
                    other => Err(self.error(
                        format!(
                            "\"{}\" is not valid prop identifier for @slot tag",
                            other.map(source).unwrap_or_default()
                        ),
                        at,
                    )),
                }
            }
            _ => Err(self.error(
                format!(
                    "\"{}\" is not a valid argument type for the @slot tag",
                    argument.trim()
                ),
                at,
            )),
        }
    }

    /// `@inject(object)`, with an object, a name or a call.
    #[inline(never)]
    fn inject(&self, argument: &str, at: At) -> Result<Node, TemplateError> {
        let value = self.expression(argument, at)?;

        if !matches!(
            describe(&value),
            "ObjectExpression" | "Identifier" | "CallExpression"
        ) {
            return Err(self.error(
                format!("\"({argument})\" is not a valid key-value pair for the @inject tag"),
                at,
            ));
        }

        Ok(Node::Inject { value, at })
    }

    /// `@newError(message)` and `@newError(message, filename, line, column)`.
    #[inline(never)]
    fn new_error(&self, argument: &str, at: At) -> Result<Node, TemplateError> {
        let (message, place) = match self.expression(argument, at)? {
            Expr::Sequence(items) => {
                let mut items = items.into_iter();

                (
                    items.next().unwrap_or(Expr::Undefined),
                    [items.next(), items.next(), items.next()],
                )
            }
            other => (other, [None, None, None]),
        };

        Ok(Node::NewError { message, place, at })
    }

    /// `@stack(name)`.
    #[inline(never)]
    fn stack(&self, argument: &str, at: At) -> Result<Node, TemplateError> {
        Ok(Node::Stack {
            name: self.stack_name(argument, "stack", at)?,
            at,
        })
    }

    /// `@pushTo(name)` and `@pushOnceTo(name)`.
    #[inline(never)]
    fn push(&self, tag: TagToken, at: At) -> Result<Node, TemplateError> {
        let once = tag.properties.name == "pushOnceTo";
        let name = self.stack_name(&tag.properties.js_arg, &tag.properties.name, at)?;

        Ok(Node::Push {
            name,
            body: self.nodes(tag.children)?,
            once,
            at,
        })
    }

    /// The name of a stack, which cannot be a sequence.
    fn stack_name(&self, argument: &str, tag: &str, at: At) -> Result<Expr, TemplateError> {
        let name = self.expression(argument, at)?;

        if matches!(name, Expr::Sequence(_)) {
            return Err(self.error(
                format!("\"{argument}\" is not a valid argument type for the \"@{tag}\" tag"),
                at,
            ));
        }

        Ok(name)
    }
}

/// The source of a literal or a name, as Edge writes it in a message.
fn source(expr: &Expr) -> String {
    match expr {
        Expr::String(text) => format!("'{text}'"),
        Expr::Identifier(name) => name.to_string(),
        Expr::Number(number) => Value::number(*number).to_js_string(),
        other => describe(other).to_string(),
    }
}

/// The kind of an expression, with the name JavaScript gives it, for a message.
fn describe(expr: &Expr) -> &'static str {
    match expr {
        Expr::Path(_, steps) => match steps.last() {
            Some(Step::Call { .. }) => "CallExpression",
            _ => "MemberExpression",
        },
        Expr::Identifier(_) | Expr::Undefined => "Identifier",
        Expr::Array(_) => "ArrayExpression",
        Expr::Object(_) => "ObjectExpression",
        Expr::String(_) | Expr::Number(_) | Expr::Bool(_) | Expr::Null => "Literal",
        Expr::Template(..) => "TemplateLiteral",
        Expr::Unary(Unary::Await, _) => "AwaitExpression",
        Expr::Unary(..) => "UnaryExpression",
        Expr::Fold(_, steps) => match steps.last() {
            Some((Operator::Logical(_), _)) => "LogicalExpression",
            _ => "BinaryExpression",
        },
        Expr::Conditional(..) => "ConditionalExpression",
        Expr::Arrow(_) => "ArrowFunctionExpression",
        Expr::Assign(..) => "AssignmentExpression",
        Expr::Sequence(_) => "SequenceExpression",
    }
}

/// An expression `@include` takes as the name of a template, as Edge: a literal, a name,
/// a member, a call, a template string, a logical or a conditional expression.
fn includable(expr: &Expr) -> bool {
    match expr {
        Expr::Fold(_, steps) => steps
            .iter()
            .all(|(operator, _)| matches!(operator, Operator::Logical(_))),
        other => matches!(
            describe(other),
            "Literal"
                | "Identifier"
                | "CallExpression"
                | "TemplateLiteral"
                | "MemberExpression"
                | "ConditionalExpression"
        ),
    }
}

/// As Edge: `@{{ name }}` writes `{{ name }}`, without its line breaks.
fn escaped_mustache(text: &mut String, mustache: &MustacheToken) {
    let (open, close) = match mustache.kind {
        MustacheKind::EscapedSafeMustache => ("{{{", "}}}"),
        _ => ("{{", "}}"),
    };

    text.push_str(open);
    text.extend(mustache.properties.js_arg.split('\n'));
    text.push_str(close);
}

/// Move the text read so far into a node.
fn flush(nodes: &mut Vec<Node>, text: &mut String) {
    if !text.is_empty() {
        nodes.push(Node::Text(std::mem::take(text).into()));
    }
}

#[cfg(test)]
mod tests;
