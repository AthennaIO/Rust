//! The engine of the templates: the part of JavaScript that a template may write, as
//! `user.name ?? 'guest'` or `items.map(item => item.name).join(', ')`.
//!
//! It is an interpreter written in Rust: a template reads only the data of its render,
//! the globals of JavaScript listed in `globals.rs` and the functions of the
//! application. Nothing reaches the process, the files nor the network.
//!
//! Ported from Edge (<https://edgejs.dev>): MIT License, Copyright 2022 Harminder Virk,
//! contributors. The whole notice is in `LICENSE-EDGE.md` of this crate.

pub(crate) mod ast;
pub(crate) mod attributes;
pub(crate) mod case;
pub(crate) mod edge;
pub(crate) mod eval;
pub(crate) mod globals;
pub(crate) mod inspect;
pub(crate) mod methods;
pub(crate) mod number;
pub(crate) mod parser;
pub(crate) mod props;
pub(crate) mod stack;
pub(crate) mod truncate;
pub(crate) mod value;

#[cfg(test)]
mod tests;

/// Escape a text for HTML, as `{{ }}` does: `&`, `<`, `>`, `"`, `'` and the backtick.
pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for char in text.chars() {
        match char {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#x27;"),
            '`' => escaped.push_str("&#x60;"),
            other => escaped.push(other),
        }
    }

    escaped
}
