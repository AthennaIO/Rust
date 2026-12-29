//! HTML attributes from an object, as `$props.toAttrs()` and `html.attrs()` of Edge write
//! them, and the classes of `html.classNames()`.

mod table;

use std::sync::Arc;

use super::escape;
use super::eval::{Budget, MAX_DEPTH, Result};
use super::value::{Value, own_entries};

/// The namespaces of Alpine.js: an object under one of these keys gives an attribute for
/// each of its keys, as `xOn: { click: 'open = true' }` gives `x-on:click="open = true"`.
const ALPINE: [(&str, &str); 4] = [
    ("x", "x-"),
    ("xOn", "x-on:"),
    ("xBind", "x-bind:"),
    ("xTransition", "x-transition:"),
];

/// The attributes of an object, as `class="a b" id="x" disabled`.
///
/// As Edge: a falsy value leaves its attribute out, `true` writes the name alone, `class`
/// takes what `html.classNames()` takes, and a list is joined with spaces, or with commas
/// for the attributes that want them, as `accept`. Unlike Edge, the values are escaped, so
/// a value cannot close its quotes.
pub(crate) fn attributes(props: &Value, budget: &mut Budget) -> Result<String> {
    let mut written = Vec::new();

    write(props, None, &mut written, budget, 0)?;

    Ok(written.join(" "))
}

fn write(
    props: &Value,
    namespace: Option<&str>,
    written: &mut Vec<String>,
    budget: &mut Budget,
    depth: usize,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err("Maximum call stack size exceeded".into());
    }

    for (key, value) in own_entries(props) {
        budget.charge(1)?;

        let key: Arc<str> = match namespace {
            Some(namespace) => format!("{namespace}{key}").into(),
            None => key,
        };

        if !value.truthy() {
            continue;
        }

        if let Some((_, namespace)) = ALPINE.iter().find(|(name, _)| **name == *key)
            && value.type_of() == "object"
        {
            write(&value, Some(namespace), written, budget, depth + 1)?;
            continue;
        }

        let Some((attribute, commas)) = find(&key) else {
            continue;
        };

        if matches!(value, Value::Bool(true)) {
            written.push(attribute);
            continue;
        }

        let text = if &*key == "class" {
            class_names(std::slice::from_ref(&value), budget)?
        } else if let Value::Array(items) = &value {
            let items: Vec<String> = items.borrow().iter().map(list_item).collect();

            items.join(if commas { "," } else { " " })
        } else {
            value.to_js_string()
        };

        written.push(format!("{attribute}=\"{}\"", escape(&text)));
    }

    Ok(())
}

/// An item of a list, as `join` writes it: `null` and `undefined` are empty.
fn list_item(value: &Value) -> String {
    match value {
        Value::Undefined | Value::Null => String::new(),
        other => other.to_js_string(),
    }
}

/// The name a key is written with, and whether its list is joined with commas, as
/// `find()` of `property-information` gives them. `None` for the keys it leaves out.
fn find(key: &str) -> Option<(String, bool)> {
    let normal = key.to_lowercase();

    // `property-information` looks the name up with `in`, which finds these in the
    // prototype of the object, and has no attribute for them.
    if matches!(normal.as_str(), "constructor" | "__proto__") {
        return None;
    }

    if let Ok(index) = table::ATTRIBUTES.binary_search_by(|(name, ..)| (*name).cmp(&normal)) {
        let (_, attribute, commas) = table::ATTRIBUTES[index];

        return Some((attribute.to_string(), commas));
    }

    Some((
        data_attribute(key).unwrap_or_else(|| key.to_string()),
        false,
    ))
}

/// `dataFooBar` as `data-foo-bar`, as `property-information` writes the `data-*` names.
fn data_attribute(key: &str) -> Option<String> {
    let rest = key.get(4..)?;
    let valid = key.len() > 4
        && key[..4].eq_ignore_ascii_case("data")
        && rest
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || matches!(char, '-' | '_' | '.' | ':'));

    if !valid || rest.starts_with('-') {
        return None;
    }

    // A name with a dash and a small letter after it is written as it is.
    let bytes = rest.as_bytes();

    if bytes
        .windows(2)
        .any(|pair| pair[0] == b'-' && pair[1].is_ascii_lowercase())
    {
        return None;
    }

    let mut dashes = String::new();

    for char in rest.chars() {
        if char.is_ascii_uppercase() {
            dashes.push('-');
            dashes.push(char.to_ascii_lowercase());
        } else {
            dashes.push(char);
        }
    }

    if !dashes.starts_with('-') {
        dashes.insert(0, '-');
    }

    Some(format!("data{dashes}"))
}

/// The classes of values, as `classnames` joins them: texts and numbers as they are, lists
/// flattened, and the keys of an object whose values are true.
pub(crate) fn class_names(values: &[Value], budget: &mut Budget) -> Result<String> {
    let mut classes = String::new();
    // What is left to read, the last first, with how deep it is in lists.
    let mut pending: Vec<(Value, usize)> = values
        .iter()
        .rev()
        .map(|value| (value.clone(), 0))
        .collect();

    while let Some((value, depth)) = pending.pop() {
        budget.charge(1)?;

        if !value.truthy() {
            continue;
        }

        let class = match &value {
            Value::String(text) | Value::Safe(text) => text.to_string(),
            Value::Number(_) => value.to_js_string(),
            Value::Array(items) => {
                if depth >= MAX_DEPTH {
                    return Err("Maximum call stack size exceeded".into());
                }

                pending.extend(
                    items
                        .borrow()
                        .iter()
                        .rev()
                        .map(|item| (item.clone(), depth + 1)),
                );
                continue;
            }
            Value::Object(_) => {
                let keys: Vec<String> = own_entries(&value)
                    .into_iter()
                    .filter(|(_, value)| value.truthy())
                    .map(|(key, _)| key.to_string())
                    .collect();

                keys.join(" ")
            }
            _ => String::new(),
        };

        if class.is_empty() {
            continue;
        }

        if !classes.is_empty() {
            classes.push(' ');
        }

        classes.push_str(&class);
        // A list that holds the same list many times stops at the limit of the text.
        budget.text(classes.len())?;
    }

    Ok(classes)
}
