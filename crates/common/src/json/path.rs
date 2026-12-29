//! Paths to a value inside another: `user.name`, `users[0].name` or `users.0.name`.
//!
//! A key that has a dot in its name wins over the path:
//! in `{ "user.name": 1 }`, the path `user.name` is that key.

use serde_json::{Map, Value};

/// The longest gap that `set` fills with `null` in a list. A path that comes from a
/// request, such as `items.999999999`, would otherwise use all the memory.
const MAX_GAP: usize = 1000;

#[derive(Debug)]
enum Segment {
    Key(String),
    Index(usize),
}

impl Segment {
    fn index(&self) -> Option<usize> {
        match self {
            Self::Index(index) => Some(*index),
            Self::Key(key) if !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_digit()) => {
                key.parse().ok()
            }
            Self::Key(_) => None,
        }
    }

    fn key(&self) -> String {
        match self {
            Self::Key(key) => key.clone(),
            Self::Index(index) => index.to_string(),
        }
    }

    /// An empty value of the kind that this segment goes inside.
    fn container(&self) -> Value {
        match self.index() {
            Some(_) => Value::Array(Vec::new()),
            None => Value::Object(Map::new()),
        }
    }
}

fn parse(path: &str) -> Vec<Segment> {
    let mut segments = Vec::new();

    for part in path.split('.') {
        let (name, mut rest) = part.split_at(part.find('[').unwrap_or(part.len()));

        if !name.is_empty() || rest.is_empty() {
            segments.push(Segment::Key(name.to_string()));
        }

        while let Some(inside) = rest.strip_prefix('[') {
            let Some(end) = inside.find(']') else {
                // Not a valid index, so it is part of the name.
                segments.push(Segment::Key(rest.to_string()));
                break;
            };
            let name =
                inside[..end].trim_matches(|character| character == '"' || character == '\'');

            segments.push(match name.parse() {
                Ok(index) => Segment::Index(index),
                Err(_) => Segment::Key(name.to_string()),
            });
            rest = &inside[end + 1..];
        }
    }

    segments
}

/// The segments of a path, or the whole path when it is a key of the value.
fn segments(value: &Value, path: &str) -> Vec<Segment> {
    match value {
        Value::Object(map) if map.contains_key(path) => vec![Segment::Key(path.to_string())],
        _ => parse(path),
    }
}

fn child<'a>(value: &'a Value, segment: &Segment) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map.get(&segment.key()),
        Value::Array(list) => list.get(segment.index()?),
        _ => None,
    }
}

fn child_mut<'a>(value: &'a mut Value, segment: &Segment) -> Option<&'a mut Value> {
    match value {
        Value::Object(map) => map.get_mut(&segment.key()),
        Value::Array(list) => list.get_mut(segment.index()?),
        _ => None,
    }
}

/// The place of a segment inside a list or an object, created with `null` if needed.
fn entry<'a>(value: &'a mut Value, segment: &Segment) -> Option<&'a mut Value> {
    match value {
        Value::Object(map) => Some(map.entry(segment.key()).or_insert(Value::Null)),
        Value::Array(list) => {
            let index = segment.index()?;

            if index > list.len() + MAX_GAP {
                return None;
            }

            if index >= list.len() {
                list.resize(index + 1, Value::Null);
            }

            list.get_mut(index)
        }
        _ => None,
    }
}

/// Find a value. An empty path is the value itself.
pub(crate) fn get<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    if path.is_empty() {
        return Some(value);
    }

    segments(value, path).iter().try_fold(value, child)
}

/// Write a value, creating the objects and lists in the way. A value in the way that is
/// not an object or a list is replaced by one. Returns `false` when it was not possible,
/// such as with an empty path.
pub(crate) fn set(root: &mut Value, path: &str, new: Value) -> bool {
    if path.is_empty() {
        return false;
    }

    let segments = segments(root, path);
    let Some((last, parents)) = segments.split_last() else {
        return false;
    };

    if root.is_null() {
        *root = segments[0].container();
    }

    let mut current = root;

    for (position, segment) in parents.iter().enumerate() {
        let Some(slot) = entry(current, segment) else {
            return false;
        };

        if !slot.is_object() && !slot.is_array() {
            *slot = segments[position + 1].container();
        }

        current = slot;
    }

    match entry(current, last) {
        Some(slot) => {
            *slot = new;
            true
        }
        None => false,
    }
}

/// Remove a value and return it. The other keys keep their order.
pub(crate) fn remove(root: &mut Value, path: &str) -> Option<Value> {
    let segments = segments(root, path);
    let (last, parents) = segments.split_last()?;
    let parent = parents
        .iter()
        .try_fold(root, |value, segment| child_mut(value, segment))?;

    match parent {
        Value::Object(map) => map.shift_remove(&last.key()),
        Value::Array(list) => {
            let index = last.index()?;

            (index < list.len()).then(|| list.remove(index))
        }
        _ => None,
    }
}

/// A new value with only the paths that exist, in the same places.
pub(crate) fn pick(value: &Value, paths: &[&str]) -> Value {
    let mut picked = Value::Object(Map::new());

    for path in paths {
        let Some(found) = get(value, path) else {
            continue;
        };

        if let (Value::Object(source), Value::Object(target)) = (value, &mut picked)
            && source.contains_key(*path)
        {
            target.insert((*path).to_string(), found.clone());
            continue;
        }

        set(&mut picked, path, found.clone());
    }

    picked
}

/// A copy of the value without the paths.
pub(crate) fn omit(value: &Value, paths: &[&str]) -> Value {
    let mut copy = value.clone();

    for path in paths {
        remove(&mut copy, path);
    }

    copy
}
