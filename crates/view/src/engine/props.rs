//! `$props`, the props of a component, with the methods of the `ComponentProps` of Edge.

use std::sync::Arc;

use indexmap::IndexMap;

use super::attributes::attributes;
use super::eval::{Budget, Result, get};
use super::value::{Class, Object, Value, new_entries, new_props, own_entries};

/// The methods of `$props`. A prop with the same name hides its method, as in JavaScript.
pub(crate) const METHODS: [&str; 9] = [
    "all",
    "has",
    "get",
    "only",
    "except",
    "merge",
    "mergeIf",
    "mergeUnless",
    "toAttrs",
];

/// `$props` for the props of a component: their keys, and the methods.
pub(crate) fn props(values: Value) -> Value {
    let entries: IndexMap<Arc<str>, Value> = own_entries(&values).into_iter().collect();

    Value::Object(new_props(entries, values))
}

/// The props an object of `$props` was made from, `None` for any other value.
pub(crate) fn values(object: &Value) -> Option<Value> {
    match object {
        Value::Object(object) => match &object.borrow().1 {
            Class::Props(values) => Some(values.clone()),
            Class::Plain => None,
        },
        _ => None,
    }
}

/// Call a method of `$props`.
pub(crate) fn call(
    object: &Value,
    values: &Value,
    name: &str,
    arguments: Vec<Value>,
    budget: &mut Budget,
) -> Result<Value> {
    let argument = |index: usize| arguments.get(index).cloned().unwrap_or_default();

    Ok(match name {
        "all" => values.clone(),
        "has" => Value::Bool(has(values, &path(&argument(0), values))),
        "get" => match lookup(values, &path(&argument(0), values)) {
            Value::Undefined => argument(1),
            value => value,
        },
        "only" => props(pick(values, &argument(0))),
        "except" => props(omit(values, &argument(0))),
        "merge" => merge(values, &argument(0)),
        "mergeIf" if argument(0).truthy() => merge(values, &argument(1)),
        "mergeUnless" if !argument(0).truthy() => merge(values, &argument(1)),
        "mergeIf" | "mergeUnless" => object.clone(),
        "toAttrs" => Value::Safe(attributes(values, budget)?.into()),
        other => return Err(format!("$props.{other} is not a function")),
    })
}

/// The keys of a path of lodash, as `user.name` or `items[0]`. A key the object has as it
/// is stays whole.
fn path(key: &Value, object: &Value) -> Vec<Arc<str>> {
    let text: Arc<str> = match key {
        Value::Array(items) => {
            return items
                .borrow()
                .iter()
                .map(|item| Arc::from(item.to_js_string()))
                .collect();
        }
        other => other.to_js_string().into(),
    };

    let plain = !text.contains(['.', '[']);
    let own = own_entries(object).iter().any(|(name, _)| *name == text);

    if plain || own {
        return vec![text];
    }

    let mut keys = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();

    if text.starts_with('.') {
        keys.push(Arc::from(""));
    }

    while let Some(char) = chars.next() {
        match char {
            '.' => {
                if !current.is_empty() {
                    keys.push(std::mem::take(&mut current).into());
                }
            }
            '[' => {
                if !current.is_empty() {
                    keys.push(std::mem::take(&mut current).into());
                }

                let quote = chars.next_if(|next| matches!(next, '"' | '\''));
                let mut key = String::new();

                while let Some(next) = chars.next() {
                    match (next, quote) {
                        ('\\', Some(_)) => key.extend(chars.next()),
                        (next, Some(quote)) if next == quote => {}
                        (']', _) => break,
                        (next, _) => key.push(next),
                    }
                }

                keys.push(key.into());
            }
            other => current.push(other),
        }
    }

    if !current.is_empty() {
        keys.push(current.into());
    }

    keys
}

/// Whether an object has a key of its own.
fn owns(object: &Value, key: &str) -> bool {
    match object {
        Value::Object(entries) => entries.borrow().contains_key(key),
        Value::Array(_) | Value::String(_) => {
            key == "length" || own_entries(object).iter().any(|(name, _)| &**name == key)
        }
        _ => false,
    }
}

/// `has` of lodash: every key of the path is there.
fn has(object: &Value, path: &[Arc<str>]) -> bool {
    let mut current = object.clone();

    for key in path {
        if !owns(&current, key) {
            return false;
        }

        current = get(&current, &Value::String(key.clone())).unwrap_or_default();
    }

    !path.is_empty()
}

/// `get` of lodash: the value at the end of the path, `undefined` when it is not there.
fn lookup(object: &Value, path: &[Arc<str>]) -> Value {
    let mut current = object.clone();

    for key in path {
        if current.is_nullish() {
            return Value::Undefined;
        }

        current = get(&current, &Value::String(key.clone())).unwrap_or_default();
    }

    if path.is_empty() {
        Value::Undefined
    } else {
        current
    }
}

/// The paths of `only()` and `except()`: a text, or a list of them.
fn paths(keys: &Value, object: &Value) -> Vec<Vec<Arc<str>>> {
    match keys {
        Value::Array(items) => items
            .borrow()
            .iter()
            .map(|item| path(item, object))
            .collect(),
        Value::Undefined | Value::Null => Vec::new(),
        other => vec![path(other, object)],
    }
}

/// `pick` of lodash: a new object with only the paths that are there.
fn pick(object: &Value, keys: &Value) -> Value {
    let result = Value::Object(new_entries(IndexMap::new()));

    for path in paths(keys, object) {
        if has(object, &path) {
            set_path(&result, &path, lookup(object, &path));
        }
    }

    result
}

/// `omit` of lodash: a copy of the object without the paths.
fn omit(object: &Value, keys: &Value) -> Value {
    let result = copy(object);

    for path in paths(keys, object) {
        remove_path(&result, &path);
    }

    result
}

/// A new object with the keys and values of a value, as `{ ...value }`.
fn copy(value: &Value) -> Value {
    Value::Object(new_entries(own_entries(value).into_iter().collect()))
}

/// Put a value at the end of a path, making the objects on the way.
fn set_path(object: &Value, path: &[Arc<str>], value: Value) {
    let Some((last, keys)) = path.split_last() else {
        return;
    };
    let mut current = object.clone();

    for key in keys {
        let Value::Object(entries) = &current else {
            return;
        };
        let next = entries.borrow().get(key).cloned();
        let next = match next {
            Some(next @ Value::Object(_)) => next,
            _ => {
                let next = Value::Object(new_entries(IndexMap::new()));

                entries.borrow_mut().insert(key.clone(), next.clone());
                next
            }
        };

        current = next;
    }

    if let Value::Object(entries) = &current {
        entries.borrow_mut().insert(last.clone(), value);
    }
}

/// Remove the end of a path from a copy, copying the objects on the way, so the props
/// themselves do not change.
fn remove_path(object: &Value, path: &[Arc<str>]) {
    let Some((last, keys)) = path.split_last() else {
        return;
    };
    let mut current = object.clone();

    for key in keys {
        let Value::Object(entries) = &current else {
            return;
        };
        let next = entries.borrow().get(key).cloned();
        let Some(next @ (Value::Object(_) | Value::Array(_))) = next else {
            return;
        };
        let next = copy(&next);

        entries.borrow_mut().insert(key.clone(), next.clone());
        current = next;
    }

    if let Value::Object(entries) = &current {
        entries.borrow_mut().shift_remove(last);
    }
}

/// `merge()`: the defaults under the props, and the classes of both together.
///
/// Edge puts the whole defaults in the classes when their `class` is not a list; here
/// their `class` goes in, as when it is one.
fn merge(values: &Value, defaults: &Value) -> Value {
    let class = |value: &Value| lookup(value, &[Arc::from("class")]);
    let (default_class, own_class) = (class(defaults), class(values));
    let mut entries: IndexMap<Arc<str>, Value> = own_entries(defaults).into_iter().collect();

    entries.extend(own_entries(values));

    if default_class.truthy() && own_class.truthy() {
        let mut classes: Vec<Value> = Vec::new();

        for class in [default_class, own_class] {
            let items = match &class {
                Value::Array(items) => items.borrow().to_vec(),
                other => vec![other.clone()],
            };

            for item in items {
                if !classes.iter().any(|class| class.strict_equals(&item)) {
                    classes.push(item);
                }
            }
        }

        entries.insert("class".into(), Value::array(classes));
    }

    props(Value::Object(new_entries(entries)))
}

/// Whether an object is the one of `$props`.
pub(crate) fn is_props(object: &Object) -> bool {
    matches!(object.borrow().1, Class::Props(_))
}
