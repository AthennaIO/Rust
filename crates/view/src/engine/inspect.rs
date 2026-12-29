//! `inspect` of Edge, a port of `@poppinss/inspect` 1.0.1 (MIT, Harminder Virk): a value
//! written as HTML with colors, for debugging. Unlike Edge, every key and every value is
//! escaped, even the ones Edge leaves as they are.

use super::eval::{Budget, Result};
use super::number::float_to_string;
use super::value::{Value, address, own_entries};

/// How deep the lists and objects are written: deeper ones are `[Object]`.
const MAX_DEPTH: usize = 5;

/// The style of the block.
const PRE: &str = "
    padding: 30px 25px;
    background-color: rgb(6, 21, 38);
    color: rgb(214, 222, 235);
    border-radius: 6px;
    font-size: 14px;
    overflow: auto;
    white-space: pre;
    word-spacing: normal;
    word-break: normal;
    word-wrap: normal;
    tab-size: 4;
    line-height: 1.4;
    text-align: left;
  ";

/// The style of the code inside the block.
const CODE: &str = "font-family: JetBrains Mono, Menlo, Monaco, monospace;";

/// The color of each kind of value.
#[derive(Clone, Copy)]
enum Kind {
    String,
    Key,
    Boolean,
    Number,
    Null,
    Function,
    Circular,
    Undefined,
}

impl Kind {
    fn style(self) -> &'static str {
        match self {
            Kind::String => "color: rgb(173, 219, 103);",
            Kind::Key => "color: rgb(127, 219, 202);",
            Kind::Boolean => "color: rgb(247, 140, 108);",
            Kind::Number => "color: rgb(199, 146, 234);",
            Kind::Null | Kind::Function => "color: rgb(255, 203, 139);",
            Kind::Circular => "color: #f8f8f8;",
            Kind::Undefined => "color: #999;",
        }
    }
}

/// A value as the HTML of `inspect()`. Each value written is a step of the budget, and the
/// HTML stays within its limit, even for a value that holds the same list many times.
pub(crate) fn inspect(value: &Value, budget: &mut Budget) -> Result<String> {
    let mut html = format!(r#"<pre style="{PRE}"><code style="{CODE}">"#);

    write(value, 0, 0, &mut Vec::new(), &mut html, budget)?;
    html.push_str("</code></pre>");

    Ok(html)
}

/// Write a value at `depth`, its lines indented by `indentation`, inside the lists and
/// objects at the addresses of `seen`.
fn write(
    value: &Value,
    depth: usize,
    indentation: usize,
    seen: &mut Vec<usize>,
    html: &mut String,
    budget: &mut Budget,
) -> Result<()> {
    budget.charge(1)?;
    budget.text(html.len())?;

    let number = |value: f64| match value == 0.0 {
        true if value.is_sign_negative() => "-0".to_string(),
        true => "0".to_string(),
        false => float_to_string(value),
    };

    match value {
        Value::Undefined => span(Kind::Undefined, "undefined", html),
        Value::Null => span(Kind::Null, "null", html),
        Value::Bool(value) => span(Kind::Boolean, &value.to_string(), html),
        Value::Number(value) => span(Kind::Number, &number(value.float()), html),
        Value::String(text) => span(Kind::String, &quoted(text), html),
        Value::Function(function) => {
            let text = match function.name() {
                Some(name) if !name.is_empty() => format!("[Function: {name}]"),
                _ => "[Function]".to_string(),
            };

            span(Kind::Function, &text, html);
        }
        _ if depth >= MAX_DEPTH => span(Kind::String, "[Object]", html),
        _ if address(value).is_some_and(|address| seen.contains(&address)) => {
            span(Kind::Circular, "[Circular]", html);
        }
        Value::Array(items) => {
            let items = items.borrow().to_vec();

            if items.is_empty() {
                html.push_str("[]");
                return Ok(());
            }

            seen.extend(address(value));
            html.push('[');

            for (index, item) in items.iter().enumerate() {
                html.push_str(if index == 0 { "\n" } else { ",\n" });
                indent(indentation + 2, html);
                write(item, depth + 1, indentation + 2, seen, html, budget)?;
            }

            html.push('\n');
            indent(indentation, html);
            html.push(']');
            seen.truncate(seen.len() - usize::from(address(value).is_some()));
        }
        // A safe text is an object with its `value`, and a promise an object without keys.
        Value::Object(_) | Value::Safe(_) | Value::Promise(_) => {
            let entries = match value {
                Value::Safe(text) => vec![("value".into(), Value::String(text.clone()))],
                Value::Promise(_) => Vec::new(),
                _ => own_entries(value),
            };

            if entries.is_empty() {
                html.push_str("{}");
                return Ok(());
            }

            seen.extend(address(value));
            html.push('{');

            for (index, (key, item)) in entries.iter().enumerate() {
                html.push_str(if index == 0 { "\n" } else { ",\n" });
                indent(indentation + 2, html);

                let key = match key
                    .chars()
                    .all(|char| char.is_ascii_alphanumeric() || matches!(char, '_' | '$'))
                {
                    true => format!("\"{key}\""),
                    false => format!("\"{}\"", quoted(key)),
                };

                span(Kind::Key, &key, html);
                html.push_str(": ");
                write(item, depth + 1, indentation + 2, seen, html, budget)?;
            }

            html.push('\n');
            indent(indentation, html);
            html.push('}');
            seen.truncate(seen.len() - usize::from(address(value).is_some()));
        }
    }

    Ok(())
}

/// Spaces before a line.
fn indent(spaces: usize, html: &mut String) {
    html.extend(std::iter::repeat_n(' ', spaces));
}

/// A text between `'`, with `'`, `\` and the control characters escaped by `\`.
fn quoted(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);

    quoted.push('\'');

    for char in text.chars() {
        match char {
            '\'' | '\\' => {
                quoted.push('\\');
                quoted.push(char);
            }
            '\u{8}' => quoted.push_str("\\b"),
            '\t' => quoted.push_str("\\t"),
            '\n' => quoted.push_str("\\n"),
            '\u{c}' => quoted.push_str("\\f"),
            '\r' => quoted.push_str("\\r"),
            '\0'..='\u{1f}' => quoted.push_str(&format!("\\x{:02x}", u32::from(char))),
            other => quoted.push(other),
        }
    }

    quoted.push('\'');
    quoted
}

/// A part of the HTML with the color of its kind, escaped as `encodeHTML` of
/// `@poppinss/inspect` does: `&`, `\"`, `<` and `>`.
fn span(kind: Kind, text: &str, html: &mut String) {
    html.push_str(r#"<span style=""#);
    html.push_str(kind.style());
    html.push_str(r#"">"#);

    let mut chars = text.chars().peekable();

    while let Some(char) = chars.next() {
        match char {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '\\' if chars.peek() == Some(&'"') => {
                chars.next();
                html.push_str("&bsol;&quot;");
            }
            other => html.push(other),
        }
    }

    html.push_str("</span>");
}
