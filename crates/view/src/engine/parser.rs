//! Read the JavaScript of a template, as `user.name ?? 'guest'`, into an [`Expr`].
//!
//! Only the part of JavaScript that fits in a template exists: there is no `new`,
//! `function`, `class`, regular expression nor statement.

use std::sync::Arc;

use super::ast::{
    Arrow, Binary, Expr, Item, Key, Logical, Operator, Pattern, Property, PropertyKey, Step,
    Target, Unary,
};
use super::number::{float_to_string, is_js_space, parse_js_number};
use super::stack::Stack;

/// How deep an expression may nest, as `((((a))))`. A deeper one is refused before it
/// can fill the stack.
const MAX_NESTING: usize = 128;

/// How deep template strings may be written inside template strings.
const MAX_TEMPLATE_NESTING: usize = 16;

/// A mistake in the JavaScript of a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SyntaxError {
    /// What is wrong, as `Unexpected token ")"`.
    pub(crate) message: String,
    /// Where, in characters from the start of the expression.
    pub(crate) offset: usize,
}

type Result<T> = std::result::Result<T, SyntaxError>;

/// Read one expression, which may be a sequence as `'alert', { title }`.
#[cfg(test)]
pub(crate) fn parse_expression(source: &str) -> Result<Expr> {
    parse_awaiting(source).map(|(expr, _)| expr)
}

/// Read one expression, and tell whether it has an `await`.
pub(crate) fn parse_awaiting(source: &str) -> Result<(Expr, bool)> {
    parse_at(source, 0, 0)
}

/// Read one expression that starts already this deep, inside this many arrow functions.
fn parse_at(source: &str, depth: usize, arrows: usize) -> Result<(Expr, bool)> {
    let mut parser = Parser {
        tokens: tokenize(source, 0)?,
        index: 0,
        depth,
        stack: Stack::measure(),
        arrows,
        parameters: false,
        awaits: false,
    };
    let expr = parser.sequence()?;

    parser.finish()?;

    Ok((expr, parser.awaits))
}

/// Turn an expression written as a value into a pattern, as `{ name, ...rest }` in `@let`.
pub(crate) fn to_pattern(expr: Expr) -> std::result::Result<Pattern, String> {
    match expr {
        Expr::Identifier(name) => Ok(Pattern::Name(name)),
        Expr::Assign(None, target, default) => match *target {
            Target::Pattern(pattern) => Ok(Pattern::Default(Box::new(pattern), default)),
            Target::Member(..) => Err("Invalid destructuring target".into()),
        },
        Expr::Object(properties) => {
            let mut pairs = Vec::new();
            let mut rest = None;

            for property in properties {
                match property {
                    Property::Pair(key, value) => pairs.push((key, to_pattern(value)?)),
                    Property::Spread(Expr::Identifier(name)) if rest.is_none() => rest = Some(name),
                    Property::Spread(_) => return Err("Invalid rest element".into()),
                }
            }

            Ok(Pattern::Object(pairs, rest))
        }
        Expr::Array(items) => {
            let mut patterns = Vec::new();
            let mut rest = None;

            for item in items {
                match item {
                    Item::Single(Expr::Undefined) => patterns.push(None),
                    Item::Single(value) => patterns.push(Some(to_pattern(value)?)),
                    Item::Spread(Expr::Identifier(name)) if rest.is_none() => rest = Some(name),
                    Item::Spread(_) => return Err("Invalid rest element".into()),
                }
            }

            Ok(Pattern::Array(patterns, rest))
        }
        _ => Err("Invalid destructuring target".into()),
    }
}

/// A token of JavaScript.
#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    String(Arc<str>),
    /// The texts and the sources of the expressions of a template string.
    Template(Vec<Arc<str>>, Vec<(String, usize)>),
    Name(Arc<str>),
    Punct(&'static str),
    End,
}

impl Token {
    fn describe(&self) -> String {
        match self {
            Token::Number(value) => float_to_string(*value),
            Token::String(text) => format!("'{text}'"),
            Token::Template(..) => "template string".into(),
            Token::Name(name) => name.to_string(),
            Token::Punct(punct) => (*punct).to_string(),
            Token::End => "end of expression".into(),
        }
    }
}

/// The punctuators, the longest first.
const PUNCTS: &[&str] = &[
    "...", "===", "!==", "**=", "&&=", "||=", "??=", ">>>", "=>", "==", "!=", "<=", ">=", "&&",
    "||", "??", "?.", "**", "+=", "-=", "*=", "/=", "%=", "++", "--", "<<", ">>", "(", ")", "[",
    "]", "{", "}", ",", ".", ";", ":", "?", "+", "-", "*", "/", "%", "<", ">", "=", "!", "&", "|",
    "^", "~",
];

/// Names that JavaScript has, but a template does not.
const UNSUPPORTED: &[&str] = &[
    "new",
    "function",
    "class",
    "this",
    "delete",
    "yield",
    "async",
    "instanceof",
    "import",
    "super",
    "var",
    "let",
    "const",
    "return",
    "if",
    "for",
    "while",
    "do",
    "switch",
    "try",
    "throw",
    "with",
    "debugger",
];

/// Split a source into tokens, with the offset of each one.
fn tokenize(source: &str, nesting: usize) -> Result<Vec<(Token, usize)>> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;

    while index < chars.len() {
        let char = chars[index];
        let start = index;
        let next = chars.get(index + 1).copied();

        if is_js_space(char) {
            index += 1;
            continue;
        }

        if char == '/' && next == Some('/') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }

        if char == '/' && next == Some('*') {
            index += 2;
            while index < chars.len()
                && !(chars[index] == '*' && chars.get(index + 1) == Some(&'/'))
            {
                index += 1;
            }
            index += 2;
            continue;
        }

        if char.is_ascii_digit() || (char == '.' && next.is_some_and(|next| next.is_ascii_digit()))
        {
            let (value, end) = read_number(&chars, index)?;
            tokens.push((Token::Number(value), start));
            index = end;
            continue;
        }

        if char == '\'' || char == '"' {
            let (text, end) = read_string(&chars, index)?;
            tokens.push((Token::String(text.into()), start));
            index = end;
            continue;
        }

        if char == '`' {
            let (texts, sources, end) = read_template(&chars, index, nesting)?;
            tokens.push((Token::Template(texts, sources), start));
            index = end;
            continue;
        }

        if is_name_start(char) {
            while index < chars.len() && is_name_part(chars[index]) {
                index += 1;
            }
            let name: String = chars[start..index].iter().collect();
            tokens.push((Token::Name(name.into()), start));
            continue;
        }

        let punct = PUNCTS.iter().find(|punct| {
            punct
                .chars()
                .enumerate()
                .all(|(offset, expected)| chars.get(index + offset) == Some(&expected))
                // `a?.5:1` is a ternary, not an optional chain.
                && !(**punct == "?." && chars.get(index + 2).is_some_and(char::is_ascii_digit))
        });

        let Some(punct) = punct else {
            return Err(SyntaxError {
                message: format!("Unexpected character '{char}'"),
                offset: start,
            });
        };

        tokens.push((Token::Punct(punct), start));
        index += punct.len();
    }

    tokens.push((Token::End, chars.len()));

    Ok(tokens)
}

fn is_name_start(char: char) -> bool {
    char == '$' || char == '_' || char.is_alphabetic()
}

fn is_name_part(char: char) -> bool {
    is_name_start(char) || char.is_alphanumeric() || char == '\u{200c}' || char == '\u{200d}'
}

/// Read a number literal, as `42`, `1.5e3`, `.5`, `1_000` or `0xff`.
fn read_number(chars: &[char], start: usize) -> Result<(f64, usize)> {
    let digits = |index: &mut usize, valid: fn(char) -> bool| {
        while *index < chars.len() && (valid(chars[*index]) || chars[*index] == '_') {
            *index += 1;
        }
    };
    let mut index = start;

    if chars[index] == '0'
        && chars
            .get(index + 1)
            .is_some_and(|char| "xXoObB".contains(*char))
    {
        index += 2;
        digits(&mut index, |char| char.is_ascii_alphanumeric());
    } else {
        digits(&mut index, |char| char.is_ascii_digit());

        if chars.get(index) == Some(&'.') {
            index += 1;
            digits(&mut index, |char| char.is_ascii_digit());
        }

        if chars
            .get(index)
            .is_some_and(|char| *char == 'e' || *char == 'E')
        {
            index += 1;
            if chars
                .get(index)
                .is_some_and(|char| *char == '+' || *char == '-')
            {
                index += 1;
            }
            digits(&mut index, |char| char.is_ascii_digit());
        }
    }

    let invalid = || SyntaxError {
        message: "Invalid number".into(),
        offset: start,
    };

    if chars.get(index).is_some_and(|char| is_name_start(*char)) {
        return Err(invalid());
    }

    let text: String = chars[start..index]
        .iter()
        .filter(|char| **char != '_')
        .collect();
    let value = parse_js_number(&text);

    if value.is_nan() {
        return Err(invalid());
    }

    Ok((value, index))
}

/// Read the escape after a `\`: the text it stands for and where it ends.
fn read_escape(chars: &[char], index: usize) -> Result<(String, usize)> {
    let invalid = || SyntaxError {
        message: "Invalid escape sequence".into(),
        offset: index,
    };
    let hex = |from: usize, to: usize| -> Result<u32> {
        let digits: String = chars.get(from..to).ok_or_else(invalid)?.iter().collect();

        u32::from_str_radix(&digits, 16).map_err(|_| invalid())
    };
    let from_code = |code: u32| char::from_u32(code).unwrap_or('\u{fffd}').to_string();

    let Some(char) = chars.get(index) else {
        return Err(invalid());
    };

    Ok(match char {
        'n' => ("\n".into(), index + 1),
        't' => ("\t".into(), index + 1),
        'r' => ("\r".into(), index + 1),
        'b' => ("\u{8}".into(), index + 1),
        'f' => ("\u{c}".into(), index + 1),
        'v' => ("\u{b}".into(), index + 1),
        '0' if !chars.get(index + 1).is_some_and(char::is_ascii_digit) => ("\0".into(), index + 1),
        'x' => (from_code(hex(index + 1, index + 3)?), index + 3),
        'u' if chars.get(index + 1) == Some(&'{') => {
            let end = chars[index..]
                .iter()
                .position(|char| *char == '}')
                .ok_or_else(invalid)?
                + index;

            (from_code(hex(index + 2, end)?), end + 1)
        }
        'u' => {
            let high = hex(index + 1, index + 5)?;

            // A pair of surrogates, as `\ud83d\ude00`, is one character.
            if (0xd800..0xdc00).contains(&high)
                && chars.get(index + 5) == Some(&'\\')
                && chars.get(index + 6) == Some(&'u')
            {
                let low = hex(index + 7, index + 11)?;

                if (0xdc00..0xe000).contains(&low) {
                    let code = 0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00);

                    return Ok((from_code(code), index + 11));
                }
            }

            (from_code(high), index + 5)
        }
        '\r' if chars.get(index + 1) == Some(&'\n') => (String::new(), index + 2),
        '\n' | '\r' | '\u{2028}' | '\u{2029}' => (String::new(), index + 1),
        other => (other.to_string(), index + 1),
    })
}

/// Read a text literal between `'` or `"`.
fn read_string(chars: &[char], start: usize) -> Result<(String, usize)> {
    let quote = chars[start];
    let mut text = String::new();
    let mut index = start + 1;

    loop {
        match chars.get(index) {
            None | Some('\n') => {
                return Err(SyntaxError {
                    message: "Unterminated string constant".into(),
                    offset: start,
                });
            }
            Some(char) if *char == quote => return Ok((text, index + 1)),
            Some('\\') => {
                let (escaped, next) = read_escape(chars, index + 1)?;
                text.push_str(&escaped);
                index = next;
            }
            Some(char) => {
                text.push(*char);
                index += 1;
            }
        }
    }
}

/// The parts of a template string: its texts, the sources of its `${}` with where each
/// starts, and its end.
type TemplateParts = (Vec<Arc<str>>, Vec<(String, usize)>, usize);

/// Read a template string: its texts, and the sources of its `${}`.
fn read_template(chars: &[char], start: usize, nesting: usize) -> Result<TemplateParts> {
    if nesting >= MAX_TEMPLATE_NESTING {
        return Err(SyntaxError {
            message: "The template strings are nested too deeply".into(),
            offset: start,
        });
    }

    let unterminated = || SyntaxError {
        message: "Unterminated template".into(),
        offset: start,
    };
    let mut texts = Vec::new();
    let mut sources = Vec::new();
    let mut text = String::new();
    let mut index = start + 1;

    loop {
        match chars.get(index) {
            None => return Err(unterminated()),
            Some('`') => {
                texts.push(text.into());
                return Ok((texts, sources, index + 1));
            }
            Some('\\') => {
                let (escaped, next) = read_escape(chars, index + 1)?;
                text.push_str(&escaped);
                index = next;
            }
            Some('$') if chars.get(index + 1) == Some(&'{') => {
                texts.push(std::mem::take(&mut text).into());
                let end = closing_brace(chars, index + 2, nesting)?.ok_or_else(unterminated)?;
                sources.push((chars[index + 2..end].iter().collect(), index + 2));
                index = end + 1;
            }
            Some(char) => {
                text.push(*char);
                index += 1;
            }
        }
    }
}

/// The `}` that closes a `${`, skipping the texts and the braces inside it.
fn closing_brace(chars: &[char], mut index: usize, nesting: usize) -> Result<Option<usize>> {
    let mut depth = 0usize;

    while let Some(char) = chars.get(index) {
        match char {
            '{' => depth += 1,
            '}' if depth == 0 => return Ok(Some(index)),
            '}' => depth -= 1,
            '\'' | '"' => index = read_string(chars, index)?.1 - 1,
            '`' => index = read_template(chars, index, nesting + 1)?.2 - 1,
            _ => {}
        }
        index += 1;
    }

    Ok(None)
}

/// A parser of the tokens of one expression.
struct Parser {
    tokens: Vec<(Token, usize)>,
    index: usize,
    /// How deep the parser is now, to refuse an expression nested too deeply.
    depth: usize,
    /// How much of the stack the parser took, with the render that reads the template.
    stack: Stack,
    /// How many arrow functions the parser is inside. They are not async, so they cannot
    /// have `await`.
    arrows: usize,
    /// Whether the parser reads the parameters of an arrow function.
    parameters: bool,
    /// Whether the expression has an `await`.
    awaits: bool,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.peek_at(0)
    }

    fn peek_at(&self, distance: usize) -> &Token {
        self.tokens
            .get(self.index + distance)
            .map_or(&Token::End, |(token, _)| token)
    }

    fn offset(&self) -> usize {
        self.tokens.get(self.index).map_or(0, |(_, offset)| *offset)
    }

    fn next(&mut self) -> Token {
        let token = self.peek().clone();
        self.index += 1;
        token
    }

    fn is(&self, punct: &str) -> bool {
        matches!(self.peek(), Token::Punct(found) if *found == punct)
    }

    fn eat(&mut self, punct: &str) -> bool {
        let found = self.is(punct);

        if found {
            self.index += 1;
        }

        found
    }

    fn error(&self, message: impl Into<String>) -> SyntaxError {
        SyntaxError {
            message: message.into(),
            offset: self.offset(),
        }
    }

    fn unexpected(&self) -> SyntaxError {
        self.error(format!("Unexpected token \"{}\"", self.peek().describe()))
    }

    fn unsupported(&self) -> SyntaxError {
        self.error(format!(
            "\"{}\" is not supported in a template",
            self.peek().describe()
        ))
    }

    fn expect(&mut self, punct: &str) -> Result<()> {
        if self.eat(punct) {
            Ok(())
        } else {
            Err(self.unexpected())
        }
    }

    fn finish(&self) -> Result<()> {
        if *self.peek() == Token::End {
            Ok(())
        } else {
            Err(self.unexpected())
        }
    }

    /// Parse one level deeper, failing when the expression nests too deeply.
    fn nested<T>(&mut self, parse: impl FnOnce(&mut Parser) -> Result<T>) -> Result<T> {
        if self.depth >= MAX_NESTING {
            return Err(self.error("The expression is nested too deeply"));
        }

        if self.stack.exhausted() {
            return Err(self.error("Maximum call stack size exceeded"));
        }

        self.depth += 1;
        let result = parse(self);
        self.depth -= 1;

        result
    }

    /// `a, b, c`.
    fn sequence(&mut self) -> Result<Expr> {
        let first = self.assignment()?;

        if !self.is(",") {
            return Ok(first);
        }

        let mut items = vec![first];

        while self.eat(",") {
            items.push(self.assignment()?);
        }

        Ok(Expr::Sequence(items))
    }

    /// An assignment, an arrow function or a conditional.
    fn assignment(&mut self) -> Result<Expr> {
        self.nested(Parser::assignment_inner)
    }

    fn assignment_inner(&mut self) -> Result<Expr> {
        if let Some(arrow) = self.arrow()? {
            return Ok(arrow);
        }

        let start = self.offset();
        let left = self.conditional()?;
        let operator = match self.peek() {
            Token::Punct("=") => None,
            Token::Punct("+=") => Some(Binary::Add),
            Token::Punct("-=") => Some(Binary::Subtract),
            Token::Punct("*=") => Some(Binary::Multiply),
            Token::Punct("/=") => Some(Binary::Divide),
            Token::Punct("%=") => Some(Binary::Remainder),
            Token::Punct("**=") => Some(Binary::Power),
            Token::Punct("&&=" | "||=" | "??=") => return Err(self.unsupported()),
            _ => return Ok(left),
        };

        self.index += 1;

        let invalid = || SyntaxError {
            message: "Invalid assignment target".into(),
            offset: start,
        };
        let target = match left {
            Expr::Path(base, mut steps) if !steps.iter().any(Step::optional) => match steps.pop() {
                Some(Step::Member { key, .. }) => {
                    let object = if steps.is_empty() {
                        *base
                    } else {
                        Expr::Path(base, steps)
                    };

                    Target::Member(object, key)
                }
                _ => return Err(invalid()),
            },
            Expr::Identifier(name) => Target::Pattern(Pattern::Name(name)),
            other @ (Expr::Object(_) | Expr::Array(_)) if operator.is_none() => {
                Target::Pattern(to_pattern(other).map_err(|message| SyntaxError {
                    message,
                    offset: start,
                })?)
            }
            _ => return Err(invalid()),
        };
        let value = self.assignment()?;

        Ok(Expr::Assign(operator, Box::new(target), Box::new(value)))
    }

    /// An arrow function, when the next tokens start one: `x =>`, `() =>` or `(a, b) =>`.
    fn arrow(&mut self) -> Result<Option<Expr>> {
        let mut parameters = Vec::new();
        let mut rest = None;

        match (self.peek().clone(), self.peek_at(1)) {
            (Token::Name(name), Token::Punct("=>")) => {
                self.index += 1;
                parameters.push(Pattern::Name(name));
            }
            (Token::Punct("("), _) => {
                let Some(close) = self.matching_paren() else {
                    return Ok(None);
                };

                if !matches!(self.tokens.get(close + 1), Some((Token::Punct("=>"), _))) {
                    return Ok(None);
                }

                self.index += 1;
                self.parameters = true;

                while !self.is(")") {
                    if self.eat("...") {
                        match self.next() {
                            Token::Name(name) => rest = Some(name),
                            _ => {
                                self.index -= 1;
                                return Err(self.unexpected());
                            }
                        }
                        break;
                    }

                    let offset = self.offset();
                    let parameter = self.assignment()?;

                    parameters.push(
                        to_pattern(parameter).map_err(|message| SyntaxError { message, offset })?,
                    );

                    if !self.eat(",") {
                        break;
                    }
                }

                self.expect(")")?;
                self.parameters = false;
            }
            _ => return Ok(None),
        }

        self.expect("=>")?;

        if self.is("{") {
            return Err(self.error("The body of an arrow function in a template is one expression"));
        }

        self.arrows += 1;
        let body = self.assignment()?;
        self.arrows -= 1;

        Ok(Some(Expr::Arrow(Arc::new(Arrow {
            parameters,
            rest,
            body,
        }))))
    }

    /// The index of the token that closes the `(` at the current token.
    fn matching_paren(&self) -> Option<usize> {
        let mut depth = 0usize;

        for (index, (token, _)) in self.tokens.iter().enumerate().skip(self.index) {
            match token {
                Token::Punct("(" | "[" | "{") => depth += 1,
                Token::Punct(")" | "]" | "}") => {
                    depth = depth.checked_sub(1)?;

                    if depth == 0 {
                        return Some(index);
                    }
                }
                Token::End => return None,
                _ => {}
            }
        }

        None
    }

    /// `test ? yes : no`.
    fn conditional(&mut self) -> Result<Expr> {
        let test = self.binary(0)?;

        if !self.eat("?") {
            return Ok(test);
        }

        let yes = self.assignment()?;
        self.expect(":")?;
        let no = self.assignment()?;

        Ok(Expr::Conditional(
            Box::new(test),
            Box::new(yes),
            Box::new(no),
        ))
    }

    /// The operator at the current token, with its precedence. `None` is one that a
    /// template does not have, as `|`.
    fn operator(&self) -> Option<(Option<Operator>, u8)> {
        let Token::Punct(punct) = self.peek() else {
            return matches!(self.peek(), Token::Name(name) if &**name == "in")
                .then_some((Some(Operator::Binary(Binary::In)), 7));
        };

        let (operator, precedence) = match *punct {
            "??" => (Operator::Logical(Logical::Nullish), 1),
            "||" => (Operator::Logical(Logical::Or), 2),
            "&&" => (Operator::Logical(Logical::And), 3),
            "==" => (Operator::Binary(Binary::LooseEqual), 6),
            "!=" => (Operator::Binary(Binary::LooseNotEqual), 6),
            "===" => (Operator::Binary(Binary::StrictEqual), 6),
            "!==" => (Operator::Binary(Binary::StrictNotEqual), 6),
            "<" => (Operator::Binary(Binary::Less), 7),
            "<=" => (Operator::Binary(Binary::LessEqual), 7),
            ">" => (Operator::Binary(Binary::Greater), 7),
            ">=" => (Operator::Binary(Binary::GreaterEqual), 7),
            "+" => (Operator::Binary(Binary::Add), 9),
            "-" => (Operator::Binary(Binary::Subtract), 9),
            "*" => (Operator::Binary(Binary::Multiply), 10),
            "/" => (Operator::Binary(Binary::Divide), 10),
            "%" => (Operator::Binary(Binary::Remainder), 10),
            "**" => (Operator::Binary(Binary::Power), 11),
            "|" | "^" | "&" | "<<" | ">>" | ">>>" => return Some((None, 5)),
            _ => return None,
        };

        Some((Some(operator), precedence))
    }

    /// The operators of two values, by precedence. The ones of one level become one
    /// [`Expr::Fold`], run from left to right.
    fn binary(&mut self, minimum: u8) -> Result<Expr> {
        self.nested(|parser| parser.binary_inner(minimum))
    }

    fn binary_inner(&mut self, minimum: u8) -> Result<Expr> {
        let unary = self.starts_unary();
        let first = self.unary()?;
        let mut steps = Vec::new();

        while let Some((operator, precedence)) = self.operator() {
            if precedence < minimum {
                break;
            }

            let Some(operator) = operator else {
                return Err(self.unsupported());
            };

            // As in JavaScript: `-2 ** 2` is a mistake, `(-2) ** 2` is not.
            if unary && steps.is_empty() && operator == Operator::Binary(Binary::Power) {
                return Err(self.unexpected());
            }

            self.index += 1;

            // `**` groups to the right: `2 ** 3 ** 2` is `2 ** 9`.
            let next = if operator == Operator::Binary(Binary::Power) {
                precedence
            } else {
                precedence + 1
            };

            steps.push((operator, self.binary(next)?));
        }

        Ok(if steps.is_empty() {
            first
        } else {
            Expr::Fold(Box::new(first), steps)
        })
    }

    /// Whether the next token is an operator of one value, as `-` or `typeof`.
    fn starts_unary(&self) -> bool {
        match self.peek() {
            Token::Punct(punct) => matches!(*punct, "!" | "-" | "+"),
            Token::Name(name) => matches!(&**name, "typeof" | "void" | "await"),
            _ => false,
        }
    }

    /// `!a`, `-a`, `+a`, `typeof a`, `void a`, `await a`.
    fn unary(&mut self) -> Result<Expr> {
        let operator = match self.peek() {
            Token::Punct("!") => Unary::Not,
            Token::Punct("-") => Unary::Minus,
            Token::Punct("+") => Unary::Plus,
            Token::Name(name) if &**name == "typeof" => Unary::TypeOf,
            Token::Name(name) if &**name == "void" => Unary::Void,
            Token::Name(name) if &**name == "await" => {
                if self.parameters {
                    return Err(self.error("Await expression cannot be a default value"));
                }

                // As in JavaScript, where an arrow function that is not async reads `await`
                // as a name, and fails at what comes after it.
                if self.arrows > 0 {
                    self.index += 1;
                    return Err(self.unexpected());
                }

                self.awaits = true;
                Unary::Await
            }
            Token::Punct("++" | "--" | "~") => return Err(self.unsupported()),
            _ => return self.postfix(),
        };

        self.index += 1;

        let argument = self.nested(Parser::unary)?;

        Ok(Expr::Unary(operator, Box::new(argument)))
    }

    /// A value and its members and calls: `a.b`, `a?.b`, `a[0]`, `a(b)`.
    fn postfix(&mut self) -> Result<Expr> {
        let base = self.primary()?;
        let mut steps = Vec::new();

        loop {
            let step = if self.eat(".") {
                Step::Member {
                    key: Key::Name(self.property_name()?),
                    optional: false,
                }
            } else if self.eat("?.") {
                if self.eat("(") {
                    Step::Call {
                        arguments: self.arguments()?,
                        optional: true,
                    }
                } else if self.eat("[") {
                    Step::Member {
                        key: self.computed_key()?,
                        optional: true,
                    }
                } else {
                    Step::Member {
                        key: Key::Name(self.property_name()?),
                        optional: true,
                    }
                }
            } else if self.eat("[") {
                Step::Member {
                    key: self.computed_key()?,
                    optional: false,
                }
            } else if self.eat("(") {
                Step::Call {
                    arguments: self.arguments()?,
                    optional: false,
                }
            } else if matches!(self.peek(), Token::Template(..)) {
                return Err(self.error("Tagged templates are not supported in a template"));
            } else if self.is("++") || self.is("--") {
                return Err(self.unsupported());
            } else {
                break;
            };

            steps.push(step);
        }

        Ok(if steps.is_empty() {
            base
        } else {
            Expr::Path(Box::new(base), steps)
        })
    }

    /// The expression of `[key]`, after its `[`.
    fn computed_key(&mut self) -> Result<Key> {
        let key = self.nested(Parser::sequence)?;
        self.expect("]")?;

        Ok(Key::Computed(Box::new(key)))
    }

    /// The name after `.`, which may be a reserved word, as `item.default`.
    fn property_name(&mut self) -> Result<Arc<str>> {
        match self.peek().clone() {
            Token::Name(name) => {
                self.index += 1;
                Ok(name)
            }
            _ => Err(self.unexpected()),
        }
    }

    /// The arguments of a call, after its `(`.
    fn arguments(&mut self) -> Result<Vec<Item>> {
        let mut arguments = Vec::new();

        while !self.is(")") {
            arguments.push(self.item()?);

            if !self.eat(",") {
                break;
            }
        }

        self.expect(")")?;

        Ok(arguments)
    }

    /// A value of a list or of a call, which may be `...spread`.
    fn item(&mut self) -> Result<Item> {
        if self.eat("...") {
            Ok(Item::Spread(self.assignment()?))
        } else {
            Ok(Item::Single(self.assignment()?))
        }
    }

    fn primary(&mut self) -> Result<Expr> {
        let offset = self.offset();

        match self.next() {
            Token::Number(value) => Ok(Expr::Number(value)),
            Token::String(text) => Ok(Expr::String(text)),
            Token::Template(texts, sources) => {
                let mut exprs = Vec::with_capacity(sources.len());

                for (source, start) in sources {
                    let (expr, awaits) =
                        parse_at(&source, self.depth + 1, self.arrows).map_err(|error| {
                            SyntaxError {
                                message: error.message,
                                offset: start + error.offset,
                            }
                        })?;

                    self.awaits |= awaits;
                    exprs.push(expr);
                }

                Ok(Expr::Template(texts, exprs))
            }
            Token::Name(name) => match &*name {
                "true" => Ok(Expr::Bool(true)),
                "false" => Ok(Expr::Bool(false)),
                "null" => Ok(Expr::Null),
                "undefined" => Ok(Expr::Undefined),
                other if UNSUPPORTED.contains(&other) => {
                    self.index -= 1;
                    Err(self.unsupported())
                }
                _ => Ok(Expr::Identifier(name)),
            },
            Token::Punct("(") => {
                let expr = self.sequence()?;
                self.expect(")")?;
                Ok(expr)
            }
            Token::Punct("[") => self.array(),
            Token::Punct("{") => self.object(),
            Token::Punct("/") => Err(SyntaxError {
                message: "Regular expressions are not supported in a template".into(),
                offset,
            }),
            _ => {
                self.index -= 1;
                Err(self.unexpected())
            }
        }
    }

    /// A list literal, after its `[`.
    fn array(&mut self) -> Result<Expr> {
        let mut items = Vec::new();

        while !self.is("]") {
            if self.eat(",") {
                // A hole, as in `[a, , b]`.
                items.push(Item::Single(Expr::Undefined));
                continue;
            }

            items.push(self.item()?);

            if !self.eat(",") {
                break;
            }
        }

        self.expect("]")?;

        Ok(Expr::Array(items))
    }

    /// An object literal, after its `{`.
    fn object(&mut self) -> Result<Expr> {
        let mut properties = Vec::new();

        while !self.is("}") {
            if self.eat("...") {
                properties.push(Property::Spread(self.assignment()?));
            } else {
                properties.push(self.property()?);
            }

            if !self.eat(",") {
                break;
            }
        }

        self.expect("}")?;

        Ok(Expr::Object(properties))
    }

    /// `key: value`, `key`, `[key]: value`, or `key = default` of a pattern.
    fn property(&mut self) -> Result<Property> {
        let key = match self.next() {
            Token::Name(name) => PropertyKey::Static(name),
            Token::String(text) => PropertyKey::Static(text),
            Token::Number(value) => PropertyKey::Static(float_to_string(value).into()),
            Token::Punct("[") => {
                let key = self.assignment()?;
                self.expect("]")?;
                PropertyKey::Computed(key)
            }
            _ => {
                self.index -= 1;
                return Err(self.unexpected());
            }
        };

        if self.eat(":") {
            return Ok(Property::Pair(key, self.assignment()?));
        }

        let PropertyKey::Static(name) = &key else {
            return Err(self.unexpected());
        };

        if self.is("(") {
            return Err(self.error("Methods are not supported in a template"));
        }

        // `{ name }` is `{ name: name }`; `{ name = 'Ana' }` is only valid as a pattern.
        let value = if self.eat("=") {
            let default = self.assignment()?;
            let target = Target::Pattern(Pattern::Name(name.clone()));

            Expr::Assign(None, Box::new(target), Box::new(default))
        } else {
            Expr::Identifier(name.clone())
        };

        Ok(Property::Pair(key, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(source: &str) -> Expr {
        match parse_expression(source) {
            Ok(expr) => expr,
            Err(error) => unreachable!("{source}: {error:?}"),
        }
    }

    fn error(source: &str) -> String {
        match parse_expression(source) {
            Ok(expr) => unreachable!("{source} parsed as {expr:?}"),
            Err(error) => error.message,
        }
    }

    #[test]
    fn reads_the_expressions_of_templates() {
        for source in [
            "user.name",
            "items.length > 2 && name",
            "a ? 'x' : b ? 'y' : 'z'",
            "`Née ${name}! ${`nested ${1 + 1}`}`",
            "items.map(item => item * 2).join(', ')",
            "items.filter((item, index) => index > 0)",
            "((...rest) => rest.length)(1, 2)",
            "user?.address?.city ?? 'none'",
            "{ title, ...rest, 'data-id': 1, [key]: 2 }",
            "[1, , 3, ...rest]",
            "'alert', { title: 'Hello' }",
            "total = total + 1",
            "total += 1",
            "user.name = 'Ana'",
            "{ name, ...rest } = user",
            "[first, second = 2, ...others] = items",
            "2 ** 3 ** 2",
            "typeof x === 'undefined'",
            "(item, index) in items",
            "a?.[0]?.(1)",
            "item.default",
            "0x1f + 1_000 + .5 + 1e3",
            "// a comment\n name /* another */",
        ] {
            parse(source);
        }
    }

    #[test]
    fn refuses_what_a_template_does_not_have() {
        assert!(error("new Date()").contains("\"new\" is not supported"));
        assert!(error("function () {}").contains("\"function\" is not supported"));
        assert!(error("/abc/.test(name)").contains("Regular expressions"));
        assert!(error("a | b").contains("\"|\" is not supported"));
        assert!(error("count++").contains("\"++\" is not supported"));
        assert!(error("a ||= b").contains("\"||=\" is not supported"));
        assert!(error("items.map(item => { return item })").contains("one expression"));
        assert!(error("user.").contains("Unexpected token"));
        assert!(error("'open").contains("Unterminated string"));
        assert!(error("a b").contains("Unexpected token \"b\""));
        assert!(error("user?.name = 'Ana'").contains("Invalid assignment target"));
        assert!(error("user.name() = 1").contains("Invalid assignment target"));
        assert!(error("1 = 2").contains("Invalid assignment target"));
        assert!(error("1abc").contains("Invalid number"));
    }

    #[test]
    fn groups_as_javascript() {
        let Expr::Fold(_, steps) = parse("2 ** 3 ** 2") else {
            unreachable!()
        };
        assert!(matches!(steps.as_slice(), [(_, Expr::Fold(..))]));

        let Expr::Fold(_, steps) = parse("a && b || c") else {
            unreachable!()
        };
        assert_eq!(steps.len(), 2);

        let Expr::Fold(_, steps) = parse("a || b && c") else {
            unreachable!()
        };
        assert!(matches!(
            steps.as_slice(),
            [(Operator::Logical(Logical::Or), Expr::Fold(..))]
        ));

        let Expr::Path(_, steps) = parse("a?.b.c()") else {
            unreachable!()
        };
        assert_eq!(steps.len(), 3);

        assert!(matches!(parse("x ? .5 : 1"), Expr::Conditional(..)));
    }

    #[test]
    fn reads_await_as_javascript_does() {
        assert!(matches!(parse("await a"), Expr::Unary(Unary::Await, _)));
        assert!(matches!(parse("-await a"), Expr::Unary(Unary::Minus, _)));
        assert!(matches!(parse("await a + 1"), Expr::Fold(..)));
        assert!(parse_awaiting("`${await a}`").is_ok_and(|(_, awaits)| awaits));
        assert!(parse_awaiting("'await'").is_ok_and(|(_, awaits)| !awaits));

        // The mistakes of Edge, at the same places.
        let wrong = |source: &str| match parse_expression(source) {
            Ok(expr) => unreachable!("{source} parsed as {expr:?}"),
            Err(error) => (error.message, error.offset),
        };

        assert_eq!(wrong("await a ** 2"), ("Unexpected token \"**\"".into(), 8));
        assert_eq!(wrong("-a ** 2"), ("Unexpected token \"**\"".into(), 3));
        assert_eq!(
            wrong("typeof a ** 2"),
            ("Unexpected token \"**\"".into(), 9)
        );
        assert!(parse_expression("(-a) ** 2").is_ok());
        assert!(parse_expression("2 ** -a").is_ok());
        assert_eq!(wrong("list.map(x => await x)").1, 20);
        assert_eq!(wrong("list.map(x => `${await x}`)").1, 23);
        assert_eq!(
            wrong("((a = await n) => a)()"),
            ("Await expression cannot be a default value".into(), 6)
        );
        assert_eq!(wrong("await").1, 5);
        assert_eq!(wrong("await = 1").1, 6);
        assert_eq!(wrong("await.x").1, 5);
    }

    #[test]
    fn refuses_what_is_nested_too_deeply() {
        // Past 128 levels, or before when the frames of the build take the whole stack.
        let refused = |source: &str| {
            let error = error(source);

            error == "The expression is nested too deeply"
                || error == "Maximum call stack size exceeded"
        };

        assert!(refused(&format!(
            "{}a{}",
            "(".repeat(100_000),
            ")".repeat(100_000)
        )));
        assert!(refused(&format!("{}a", "!".repeat(100_000))));
        assert!(refused(&format!("{}a", "await ".repeat(100_000))));
        assert!(refused(&format!("{}1", "- ".repeat(100_000))));
        assert!(refused(&format!(
            "{}1{}",
            "[".repeat(100_000),
            "]".repeat(100_000)
        )));
        assert!(refused(&format!("2{}", " ** 2".repeat(100_000))));
        assert!(refused(&format!("{}a", "x => ".repeat(100_000))));
        assert!(refused(&format!(
            "{}1{}",
            "f(".repeat(100_000),
            ")".repeat(100_000)
        )));
        assert!(error(&format!("{}a", "!".repeat(200))).contains("nested too deeply"));

        let templates = format!("{}{}", "`${".repeat(1000), "}`".repeat(1000));
        assert!(error(&templates).contains("nested too deeply"));

        // A long chain is not deep: it is one node with many steps.
        parse(&format!("1{}", " + 1".repeat(100_000)));
        parse(&format!("a{}", ".b".repeat(100_000)));
    }
}
