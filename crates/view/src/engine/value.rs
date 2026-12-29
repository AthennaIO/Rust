//! The values of a template, with the rules of JavaScript.
//!
//! Lists and objects are shared, as in JavaScript: `items.push(1)` changes every copy.
//! Two things keep a render from hurting the process:
//!
//! - dropping a value never goes deep in the stack, even a list nested 100 000 times;
//! - a list that contains itself, or a function kept in the names it sees, is emptied
//!   when the render ends, so it does not stay in memory.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use indexmap::IndexMap;
use serde_json::Value as Json;

use super::eval::Function;
use super::number::{Number, parse_js_number};

/// How deep a value is read when it is written as a text or as JSON.
pub(crate) const MAX_NESTING: usize = 128;

/// The items of a list.
#[derive(Default)]
pub(crate) struct Items(pub(crate) Vec<Value>);

/// The keys and values of an object, or the names of a scope, and what the object is.
#[derive(Default)]
pub(crate) struct Entries(pub(crate) IndexMap<Arc<str>, Value>, pub(crate) Class);

/// What an object is, besides its keys and values.
#[derive(Default)]
pub(crate) enum Class {
    /// An object of JavaScript.
    #[default]
    Plain,
    /// The `$props` of a component, with the props it was made from: it has the methods
    /// `all`, `get`, `has`, `only`, `except`, `merge`, `mergeIf`, `mergeUnless` and
    /// `toAttrs`, as the `ComponentProps` of Edge.
    Props(Value),
}

impl Entries {
    /// Take out the values the entries hold, for [`release`].
    pub(crate) fn take(&mut self, stack: &mut Vec<Value>) {
        stack.extend(self.0.drain(..).map(|(_, value)| value));

        if let Class::Props(value) = std::mem::take(&mut self.1) {
            stack.push(value);
        }
    }
}

/// A list of a template.
pub(crate) type List = Rc<RefCell<Items>>;

/// An object of a template, with its keys in the order they were written.
pub(crate) type Object = Rc<RefCell<Entries>>;

impl Deref for Items {
    type Target = Vec<Value>;

    fn deref(&self) -> &Vec<Value> {
        &self.0
    }
}

impl DerefMut for Items {
    fn deref_mut(&mut self) -> &mut Vec<Value> {
        &mut self.0
    }
}

impl Drop for Items {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            release(std::mem::take(&mut self.0));
        }
    }
}

impl Deref for Entries {
    type Target = IndexMap<Arc<str>, Value>;

    fn deref(&self) -> &IndexMap<Arc<str>, Value> {
        &self.0
    }
}

impl DerefMut for Entries {
    fn deref_mut(&mut self) -> &mut IndexMap<Arc<str>, Value> {
        &mut self.0
    }
}

impl Drop for Entries {
    fn drop(&mut self) {
        if !self.0.is_empty() || matches!(self.1, Class::Props(_)) {
            let mut stack = Vec::new();

            self.take(&mut stack);
            release(stack);
        }
    }
}

/// Drop values without going deep in the stack: what only they own is taken out first.
pub(crate) fn release(mut stack: Vec<Value>) {
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(list) => {
                if let Ok(cell) = Rc::try_unwrap(list) {
                    stack.append(&mut cell.into_inner().0);
                }
            }
            Value::Object(object) => {
                if let Ok(cell) = Rc::try_unwrap(object) {
                    cell.into_inner().take(&mut stack);
                }
            }
            Value::Function(function) => {
                if let Ok(function) = Rc::try_unwrap(function) {
                    function.release(&mut stack);
                }
            }
            Value::Promise(value) => {
                if let Ok(value) = Rc::try_unwrap(value) {
                    stack.push(value);
                }
            }
            _ => {}
        }
    }
}

/// A list or an object made while a render runs.
enum Tracked {
    List(Weak<RefCell<Items>>),
    Object(Weak<RefCell<Entries>>),
}

impl Tracked {
    fn alive(&self) -> bool {
        match self {
            Tracked::List(list) => list.strong_count() > 0,
            Tracked::Object(object) => object.strong_count() > 0,
        }
    }
}

/// The lists and objects made by the renders running in this thread.
#[derive(Default)]
struct Heap {
    renders: usize,
    tracked: Vec<Tracked>,
    prune_at: usize,
}

thread_local! {
    static HEAP: RefCell<Heap> = RefCell::default();
}

fn track(tracked: Tracked) {
    HEAP.with(|heap| {
        let Ok(mut heap) = heap.try_borrow_mut() else {
            return;
        };

        if heap.renders == 0 {
            return;
        }

        heap.tracked.push(tracked);

        if heap.tracked.len() >= heap.prune_at {
            heap.tracked.retain(Tracked::alive);
            heap.prune_at = (heap.tracked.len() * 2).max(1024);
        }
    });
}

/// Empties every list and object made during a render when it is dropped, so the ones
/// that hold each other do not stay in memory.
///
/// It lives in the thread of the render: it cannot cross an `.await` to another thread.
pub(crate) struct Collector(PhantomData<*const ()>);

/// The texts made from values in the render of this thread: the longest one it may make,
/// the steps the render has left, the work they did since the budget last counted it, and
/// whether one passed the limit.
#[derive(Debug, Clone, Copy)]
struct Writing {
    limit: usize,
    steps: u64,
    work: u64,
    over: bool,
}

thread_local! {
    static WRITING: Cell<Writing> = const {
        Cell::new(Writing {
            limit: usize::MAX,
            steps: u64::MAX,
            work: 0,
            over: false,
        })
    };
}

/// The limits of the texts made from values while it lives, as a list that holds the same
/// list many times would make a text without end. It lives in the thread of the render, and
/// gives the limits of the render around it back when it ends.
#[derive(Debug)]
pub(crate) struct TextLimit(Writing, PhantomData<*const ()>);

impl TextLimit {
    /// Make the texts from values stop at `limit` bytes, or once their work passes `steps`.
    pub(crate) fn set(limit: usize, steps: u64) -> TextLimit {
        let around = WRITING.replace(Writing {
            limit,
            steps,
            work: 0,
            over: false,
        });

        TextLimit(around, PhantomData)
    }
}

impl Drop for TextLimit {
    fn drop(&mut self) {
        WRITING.set(self.0);
        MEASURED.set(None);
    }
}

/// The work of the texts made from values since the last call, and whether one passed the
/// limit, which it keeps saying until the render ends.
pub(crate) fn written() -> (u64, bool) {
    let writing = WRITING.get();

    WRITING.set(Writing { work: 0, ..writing });

    (writing.work, writing.over)
}

/// Let the texts made from values work for `steps` more steps.
pub(crate) fn allow(steps: u64) {
    WRITING.set(Writing {
        steps,
        ..WRITING.get()
    });
}

/// Why a text made from a value stopped before its end in this render: too long, or out
/// of steps.
pub(crate) fn stopped() -> Option<&'static str> {
    let writing = WRITING.get();

    if writing.over {
        Some(TOO_LONG_TEXT)
    } else if writing.work > writing.steps {
        Some(TOO_MANY_STEPS)
    } else {
        None
    }
}

/// The bytes of a text that one step goes through, as reading, copying or comparing it.
pub(crate) const TEXT_STEP: usize = 8;

/// The error of a text longer than a render may make.
pub(crate) const TOO_LONG_TEXT: &str = "Invalid string length";

/// The error of a render that used all its steps.
pub(crate) const TOO_MANY_STEPS: &str = "The template ran for too long";

/// Count the work of writing a value into `text`. `false` once a text passed the limit or
/// the work passed the steps left: then nothing more is written.
fn spend(text: &str, work: usize) -> bool {
    let mut writing = WRITING.get();

    writing.work = writing
        .work
        .saturating_add(u64::try_from(work).unwrap_or(u64::MAX));
    writing.over |= text.len() > writing.limit;
    WRITING.set(writing);

    !writing.over && writing.work <= writing.steps
}

impl Collector {
    /// Start to collect. A render inside another one leaves the collection to it.
    pub(crate) fn start() -> Collector {
        HEAP.with(|heap| {
            if let Ok(mut heap) = heap.try_borrow_mut() {
                heap.renders += 1;
            }
        });

        Collector(PhantomData)
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        let tracked = HEAP.with(|heap| {
            let Ok(mut heap) = heap.try_borrow_mut() else {
                return Vec::new();
            };

            heap.renders = heap.renders.saturating_sub(1);

            if heap.renders == 0 {
                heap.prune_at = 0;
                std::mem::take(&mut heap.tracked)
            } else {
                Vec::new()
            }
        });

        // Take everything out first, so that no drop goes deep.
        let mut taken = Vec::new();

        for item in tracked {
            match item {
                Tracked::List(list) => {
                    if let Some(list) = list.upgrade()
                        && let Ok(mut items) = list.try_borrow_mut()
                    {
                        taken.append(&mut items.0);
                    }
                }
                Tracked::Object(object) => {
                    if let Some(object) = object.upgrade()
                        && let Ok(mut entries) = object.try_borrow_mut()
                    {
                        entries.take(&mut taken);
                    }
                }
            }
        }

        release(taken);
    }
}

/// A value of a template.
#[derive(Clone, Default)]
pub(crate) enum Value {
    /// A missing value: a name that has no value, or a key that is not there.
    #[default]
    Undefined,
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number.
    Number(Number),
    /// A text.
    String(Arc<str>),
    /// HTML that `{{ }}` writes as it is, from `html.safe()`.
    Safe(Arc<str>),
    /// A list.
    Array(List),
    /// An object.
    Object(Object),
    /// A function, of the application or written in the template.
    Function(Rc<Function>),
    /// What an async function of the application gives: `await` reads its value.
    Promise(Rc<Value>),
}

impl fmt::Debug for Value {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_js_string())
    }
}

impl Value {
    /// A text value.
    pub(crate) fn string(text: impl Into<Arc<str>>) -> Value {
        Value::String(text.into())
    }

    /// A number value, an integer when it is one.
    pub(crate) fn number(value: f64) -> Value {
        Value::Number(Number::from_float(value))
    }

    /// A list value.
    pub(crate) fn array(items: Vec<Value>) -> Value {
        let list = Rc::new(RefCell::new(Items(items)));

        track(Tracked::List(Rc::downgrade(&list)));

        Value::Array(list)
    }

    /// An object value.
    pub(crate) fn object(entries: IndexMap<Arc<str>, Value>) -> Value {
        Value::Object(new_entries(entries))
    }

    /// A value from JSON. What is nested deeper than [`MAX_NESTING`] is `null`.
    pub(crate) fn from_json(json: &Json) -> Value {
        from_json(json, 0)
    }

    /// The value as JSON, as an argument of a function of the application:
    /// `undefined` and functions are `None`.
    ///
    /// # Errors
    ///
    /// Fails for a list or an object that contains itself, or that is too deep.
    pub(crate) fn to_json(&self) -> Result<Option<Json>, String> {
        to_json(self, &mut Vec::new())
    }

    /// The value is true in an `if`: all but `false`, `0`, `NaN`, `""`, `null` and `undefined`.
    pub(crate) fn truthy(&self) -> bool {
        match self {
            Value::Undefined | Value::Null => false,
            Value::Bool(value) => *value,
            Value::Number(Number::Int(value)) => *value != 0,
            Value::Number(Number::Float(value)) => *value != 0.0 && !value.is_nan(),
            Value::String(text) | Value::Safe(text) => !text.is_empty(),
            Value::Array(_) | Value::Object(_) | Value::Function(_) | Value::Promise(_) => true,
        }
    }

    /// The text of `typeof value`.
    pub(crate) fn type_of(&self) -> &'static str {
        match self {
            Value::Undefined => "undefined",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Function(_) => "function",
            Value::Null
            | Value::Safe(_)
            | Value::Array(_)
            | Value::Object(_)
            | Value::Promise(_) => "object",
        }
    }

    /// The value is `null` or `undefined`.
    pub(crate) fn is_nullish(&self) -> bool {
        matches!(self, Value::Undefined | Value::Null)
    }

    /// The text of `String(value)`: lists join with `,`, objects are `[object Object]`.
    pub(crate) fn to_js_string(&self) -> String {
        let mut text = String::new();
        write_string(self, &mut text, &mut Vec::new());
        text
    }

    /// The number of `Number(value)`.
    pub(crate) fn to_number(&self) -> f64 {
        match self {
            Value::Undefined => f64::NAN,
            Value::Null => 0.0,
            Value::Bool(value) => f64::from(u8::from(*value)),
            Value::Number(number) => number.float(),
            Value::String(text) | Value::Safe(text) => parse_js_number(text),
            Value::Array(_) | Value::Object(_) | Value::Function(_) | Value::Promise(_) => {
                parse_js_number(&self.to_js_string())
            }
        }
    }

    /// The value with lists, objects and functions turned into texts, as JavaScript does
    /// before `+` and `<`.
    pub(crate) fn to_primitive(&self) -> Value {
        match self {
            Value::Array(_) | Value::Object(_) | Value::Function(_) | Value::Promise(_) => {
                Value::string(self.to_js_string())
            }
            Value::Safe(text) => Value::String(text.clone()),
            other => other.clone(),
        }
    }

    /// `a === b`: the same type and value, or the same list or object.
    pub(crate) fn strict_equals(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null) => true,
            (Value::Bool(left), Value::Bool(right)) => left == right,
            (Value::Number(left), Value::Number(right)) => left.same(*right),
            (Value::String(left), Value::String(right)) => left == right,
            (Value::Safe(left), Value::Safe(right)) => Arc::ptr_eq(left, right),
            (Value::Array(left), Value::Array(right)) => Rc::ptr_eq(left, right),
            (Value::Object(left), Value::Object(right)) => Rc::ptr_eq(left, right),
            (Value::Function(left), Value::Function(right)) => Rc::ptr_eq(left, right),
            (Value::Promise(left), Value::Promise(right)) => Rc::ptr_eq(left, right),
            _ => false,
        }
    }

    /// `a == b`, with the conversions of JavaScript: `1 == "1"` and `null == undefined`.
    pub(crate) fn loose_equals(&self, other: &Value) -> bool {
        let objects = |value: &Value| {
            matches!(
                value,
                Value::Array(_)
                    | Value::Object(_)
                    | Value::Function(_)
                    | Value::Promise(_)
                    | Value::Safe(_)
            )
        };

        if self.is_nullish() || other.is_nullish() {
            return self.is_nullish() && other.is_nullish();
        }

        match (self, other) {
            (Value::String(left), Value::String(right)) => left == right,
            (
                Value::Number(_) | Value::Bool(_),
                Value::String(_) | Value::Number(_) | Value::Bool(_),
            )
            | (Value::String(_), Value::Number(_) | Value::Bool(_)) => {
                same_number(self.to_number(), other.to_number())
            }
            (left, right) if objects(left) && objects(right) => left.strict_equals(right),
            (left, right) if objects(left) => left.to_primitive().loose_equals(right),
            (left, right) => left.loose_equals(&right.to_primitive()),
        }
    }
}

/// Two numbers are equal: `NaN` is never equal, `0` equals `-0`.
#[allow(clippy::float_cmp)]
pub(crate) fn same_number(left: f64, right: f64) -> bool {
    left == right
}

impl From<bool> for Value {
    fn from(value: bool) -> Value {
        Value::Bool(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Value {
        Value::string(value)
    }
}

impl From<String> for Value {
    fn from(value: String) -> Value {
        Value::string(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Value {
        Value::Number(Number::Int(value))
    }
}

impl From<usize> for Value {
    fn from(value: usize) -> Value {
        i64::try_from(value).map_or_else(|_| Value::number(f64::NAN), Value::from)
    }
}

/// New entries of an object or of a scope, emptied when the render ends.
pub(crate) fn new_entries(entries: IndexMap<Arc<str>, Value>) -> Object {
    new_object(Entries(entries, Class::Plain))
}

/// The keys and values of a value, as `Object.entries` reads them: the ones of an object,
/// the items of a list or the characters of a text by their indexes, and none for the rest.
pub(crate) fn own_entries(value: &Value) -> Vec<(Arc<str>, Value)> {
    match value {
        Value::Object(object) => ordered(&object.borrow()),
        Value::Array(items) => items
            .borrow()
            .iter()
            .enumerate()
            .map(|(index, value)| (Arc::from(index.to_string()), value.clone()))
            .collect(),
        Value::String(text) => text
            .chars()
            .enumerate()
            .map(|(index, char)| {
                (
                    Arc::from(index.to_string()),
                    Value::string(char.to_string()),
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The `$props` of a component: its props as keys, with the value they came from.
pub(crate) fn new_props(entries: IndexMap<Arc<str>, Value>, props: Value) -> Object {
    new_object(Entries(entries, Class::Props(props)))
}

fn new_object(entries: Entries) -> Object {
    let object = Rc::new(RefCell::new(entries));

    track(Tracked::Object(Rc::downgrade(&object)));

    object
}

/// The index of a list that a key of an object stands for, as `"2"`: JavaScript lists
/// these keys first, from the smallest.
pub(crate) fn array_index(key: &str) -> Option<u32> {
    key.parse::<u32>()
        .ok()
        .filter(|index| *index != u32::MAX && (key == "0" || !key.starts_with('0')))
}

/// The keys and values of an object in the order JavaScript reads them: the keys that are
/// indexes first, from the smallest, then the others in the order they were written.
pub(crate) fn ordered(entries: &IndexMap<Arc<str>, Value>) -> Vec<(Arc<str>, Value)> {
    let pairs = entries
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()));

    if !entries.keys().any(|key| array_index(key).is_some()) {
        return pairs.collect();
    }

    let (mut indexes, others): (Vec<_>, Vec<_>) =
        pairs.partition(|(key, _)| array_index(key).is_some());

    indexes.sort_by_key(|(key, _)| array_index(key));
    indexes.extend(others);

    indexes
}

/// The address of a list or an object, to find one that contains itself.
pub(crate) fn address(value: &Value) -> Option<usize> {
    match value {
        Value::Array(list) => Some(Rc::as_ptr(list).addr()),
        Value::Object(object) => Some(Rc::as_ptr(object).addr()),
        _ => None,
    }
}

fn write_string(value: &Value, text: &mut String, seen: &mut Vec<usize>) {
    if !spend(text, 1) {
        return;
    }

    match value {
        Value::Array(list) => {
            // As JavaScript, a list inside itself is written as nothing.
            let Some(address) = address(value).filter(|address| !seen.contains(address)) else {
                return;
            };

            if seen.len() >= MAX_NESTING {
                return;
            }

            seen.push(address);

            for (index, item) in list.borrow().iter().enumerate() {
                if index > 0 {
                    text.push(',');
                }

                if !item.is_nullish() {
                    write_string(item, text, seen);
                }

                // A list that holds the same list many times stops at the limit.
                if !spend(text, 0) {
                    break;
                }
            }

            seen.pop();
        }
        Value::Undefined => text.push_str("undefined"),
        Value::Null => text.push_str("null"),
        Value::Bool(value) => text.push_str(if *value { "true" } else { "false" }),
        Value::Number(number) => text.push_str(&number.to_js_string()),
        Value::String(value) | Value::Safe(value) => {
            text.push_str(value);
            spend(text, value.len() / TEXT_STEP);
        }
        Value::Object(_) => text.push_str("[object Object]"),
        Value::Function(function) => text.push_str(&function.describe()),
        Value::Promise(_) => text.push_str("[object Promise]"),
    }
}

fn from_json(json: &Json, depth: usize) -> Value {
    if depth > MAX_NESTING {
        return Value::Null;
    }

    match json {
        Json::Null => Value::Null,
        Json::Bool(value) => Value::Bool(*value),
        Json::Number(number) => match number.as_i64() {
            Some(value) => Value::Number(Number::Int(value)),
            None => Value::number(number.as_f64().unwrap_or(f64::NAN)),
        },
        Json::String(text) => Value::string(text.as_str()),
        Json::Array(items) => Value::array(
            items
                .iter()
                .map(|item| from_json(item, depth + 1))
                .collect(),
        ),
        Json::Object(entries) => Value::object(
            entries
                .iter()
                .map(|(key, value)| (Arc::from(key.as_str()), from_json(value, depth + 1)))
                .collect(),
        ),
    }
}

/// The largest integer a float of JavaScript keeps exact, `2 ** 53`.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_992.0;

fn to_json(value: &Value, seen: &mut Vec<usize>) -> Result<Option<Json>, String> {
    let json = match value {
        Value::Undefined | Value::Function(_) => return Ok(None),
        // As `JSON.stringify`: a promise has no keys of its own.
        Value::Promise(_) => Json::Object(serde_json::Map::new()),
        Value::Null => Json::Null,
        Value::Bool(value) => Json::Bool(*value),
        Value::Number(Number::Int(value)) => Json::from(*value),
        // As `JSON.stringify`, a float without a fraction is written as an integer, so
        // `3980 / 2` fits an `i64`.
        Value::Number(Number::Float(value))
            if value.fract() == 0.0 && value.abs() < MAX_SAFE_INTEGER =>
        {
            Json::from(*value as i64)
        }
        Value::Number(Number::Float(value)) => {
            serde_json::Number::from_f64(*value).map_or(Json::Null, Json::Number)
        }
        Value::String(text) | Value::Safe(text) => Json::String(text.to_string()),
        Value::Array(_) | Value::Object(_) => {
            let address = address(value).unwrap_or_default();

            if seen.contains(&address) {
                return Err("Converting circular structure to JSON".into());
            }

            if seen.len() >= MAX_NESTING {
                return Err("The value is nested too deeply to convert to JSON".into());
            }

            seen.push(address);

            let json = match value {
                Value::Array(list) => {
                    let mut items = Vec::new();

                    for item in list.borrow().iter() {
                        items.push(to_json(item, seen)?.unwrap_or(Json::Null));
                    }

                    Json::Array(items)
                }
                Value::Object(object) => {
                    let mut entries = serde_json::Map::new();

                    for (key, item) in ordered(&object.borrow()) {
                        if let Some(item) = to_json(&item, seen)? {
                            entries.insert(key.to_string(), item);
                        }
                    }

                    Json::Object(entries)
                }
                _ => Json::Null,
            };

            seen.pop();

            json
        }
    };

    Ok(Some(json))
}

thread_local! {
    /// The last text measured, as a loop reads the `length` of the same text again. It is
    /// forgotten when the render ends.
    static MEASURED: RefCell<Option<(Arc<str>, usize)>> = const { RefCell::new(None) };
}

/// The UTF-16 units of a text, and whether they were counted now, and not kept from before.
pub(crate) fn measure(text: &Arc<str>) -> (usize, bool) {
    MEASURED.with_borrow_mut(|measured| match measured {
        Some((last, units)) if Arc::ptr_eq(last, text) => (*units, false),
        _ => {
            let units = utf16_len(text);

            *measured = Some((Arc::clone(text), units));

            (units, true)
        }
    })
}

/// The length of a text in UTF-16 units, as `text.length`: an emoji counts 2.
pub(crate) fn utf16_len(text: &str) -> usize {
    // A character is one unit, or two out of the first plane: each byte that does not continue
    // a character starts one, and a byte from `0xF0` starts one of four bytes.
    text.bytes()
        .map(|byte| usize::from(byte & 0xC0 != 0x80) + usize::from(byte >= 0xF0))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_units_of_utf16() {
        for text in [
            "",
            "abc",
            "é",
            "a😀b",
            "日本",
            "😀😀",
            "\u{ffff}\u{10000}",
            "a\u{7f}\u{80}\u{7ff}\u{800}",
        ] {
            assert_eq!(utf16_len(text), text.encode_utf16().count(), "{text:?}");
        }
    }

    #[test]
    fn writes_values_as_javascript() {
        let list = Value::array(vec![Value::from(1_i64), Value::Null, Value::from("a")]);
        let nested = Value::array(vec![Value::from(1_i64), list.clone()]);

        assert_eq!(list.to_js_string(), "1,,a");
        assert_eq!(nested.to_js_string(), "1,1,,a");
        assert_eq!(
            Value::object(IndexMap::new()).to_js_string(),
            "[object Object]"
        );
        assert_eq!(Value::Undefined.to_js_string(), "undefined");
    }

    #[test]
    fn compares_as_javascript() {
        let one = Value::from(1_i64);

        assert!(one.loose_equals(&Value::from("1")));
        assert!(!one.strict_equals(&Value::from("1")));
        assert!(Value::Null.loose_equals(&Value::Undefined));
        assert!(!Value::Null.loose_equals(&Value::from(0_i64)));
        assert!(Value::from(0_i64).loose_equals(&Value::from("")));
        assert!(!Value::number(f64::NAN).loose_equals(&Value::number(f64::NAN)));
        assert!(Value::array(vec![one.clone()]).loose_equals(&Value::from("1")));
        assert!(Value::Bool(true).loose_equals(&one));
    }

    #[test]
    fn reads_index_keys_first() {
        let object: IndexMap<Arc<str>, Value> = ["b", "10", "2", "a", "01"]
            .into_iter()
            .map(|key| (Arc::from(key), Value::Null))
            .collect();
        let keys: Vec<_> = ordered(&object)
            .into_iter()
            .map(|(key, _)| key.to_string())
            .collect();

        assert_eq!(keys, ["2", "10", "b", "a", "01"]);
    }

    #[test]
    fn survives_a_list_inside_itself() {
        let _collector = Collector::start();
        let list = Value::array(vec![Value::from(1_i64)]);

        if let Value::Array(items) = &list {
            items.borrow_mut().push(list.clone());
        }

        assert_eq!(list.to_js_string(), "1,");
        assert_eq!(
            list.to_json(),
            Err("Converting circular structure to JSON".into())
        );
    }

    #[test]
    fn empties_what_holds_itself_when_the_render_ends() {
        let weak = {
            let _collector = Collector::start();
            let list = Value::array(Vec::new());
            let Value::Array(items) = &list else {
                unreachable!()
            };

            items.borrow_mut().push(list.clone());
            Rc::downgrade(items)
        };

        assert_eq!(weak.strong_count(), 0);
    }

    #[test]
    fn drops_deep_values_without_a_deep_stack() {
        let thread = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                let mut value = Value::Null;

                for _ in 0..200_000 {
                    value = Value::array(vec![value]);
                }

                let mut object = Value::Null;

                for _ in 0..200_000 {
                    object = Value::object([(Arc::from("next"), object)].into_iter().collect());
                }

                assert_eq!(value.to_js_string(), "");
                drop(value);
                drop(object);
            });

        assert!(thread.is_ok_and(|thread| thread.join().is_ok()));
    }
}
