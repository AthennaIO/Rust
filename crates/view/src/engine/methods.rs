//! The methods of texts, lists and numbers, as `name.trim()` and `items.map(...)`.
//!
//! Texts are counted in UTF-16 units, as JavaScript does: `'é😀'.length` is 3. Rust
//! texts cannot keep half of an emoji, so a cut in its middle writes `\u{fffd}`.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;
use std::sync::LazyLock;

use icu_collator::options::{AlternateHandling, CaseLevel, CollatorOptions, Strength};
use icu_collator::preferences::{CollationCaseFirst, CollationNumericOrdering};
use icu_collator::{Collator, CollatorBorrowed, CollatorPreferences};
use icu_locale_core::Locale;

use super::eval::{Budget, Result, call_function, compare};
use super::number::{float_to_string, to_fixed};
use super::props;
use super::value::{TEXT_STEP, Value, same_number};

/// The order of `localeCompare()`: the one of Unicode for every language, as JavaScript
/// without a locale.
static COLLATOR: LazyLock<Option<CollatorBorrowed<'static>>> =
    LazyLock::new(|| Collator::try_new(Default::default(), CollatorOptions::default()).ok());

thread_local! {
    /// The collators of `localeCompare()` with a locale or options, by both, the last ones
    /// made, as a sort calls it once for each pair of items.
    static COLLATORS: RefCell<Vec<(String, Rc<CollatorBorrowed<'static>>)>> =
        const { RefCell::new(Vec::new()) };
}

/// The collator of `localeCompare(other, locales, options)`, as `Intl.Collator` makes it.
fn collator(
    locales: Option<&Value>,
    options: Option<&Value>,
) -> Result<Rc<CollatorBorrowed<'static>>> {
    let locale = match locales {
        None | Some(Value::Undefined) => None,
        Some(Value::Array(list)) => list.borrow().first().map(Value::to_js_string),
        Some(value) => Some(value.to_js_string()),
    };
    let option = |key: &str| {
        let value = match options {
            Some(Value::Object(object)) => object.borrow().0.get(key).cloned(),
            _ => None,
        };

        value.filter(|value| !matches!(value, Value::Undefined))
    };
    let numeric = option("numeric").map(|value| value.truthy());
    let case_first = option("caseFirst").map(|value| value.to_js_string());
    let sensitivity = option("sensitivity").map(|value| value.to_js_string());
    let punctuation = option("ignorePunctuation").is_some_and(|value| value.truthy());
    let key = format!("{locale:?}|{numeric:?}|{case_first:?}|{sensitivity:?}|{punctuation}");

    if let Some(found) = COLLATORS.with_borrow(|collators| {
        collators
            .iter()
            .find(|(made, _)| *made == key)
            .map(|(_, collator)| collator.clone())
    }) {
        return Ok(found);
    }

    let wrong = |name: &str, value: &str| {
        format!(
            "Value {value} out of range for String.prototype.localeCompare options property {name}"
        )
    };
    let mut preferences = match &locale {
        None => CollatorPreferences::default(),
        Some(tag) => CollatorPreferences::from(
            &Locale::try_from_str(tag).map_err(|_| "Incorrect locale information provided")?,
        ),
    };
    let mut settings = CollatorOptions::default();

    if let Some(numeric) = numeric {
        preferences.numeric_ordering = Some(if numeric {
            CollationNumericOrdering::True
        } else {
            CollationNumericOrdering::False
        });
    }

    if let Some(case_first) = &case_first {
        preferences.case_first = Some(match case_first.as_str() {
            "upper" => CollationCaseFirst::Upper,
            "lower" => CollationCaseFirst::Lower,
            "false" => CollationCaseFirst::False,
            other => return Err(wrong("caseFirst", other)),
        });
    }

    match sensitivity.as_deref() {
        None | Some("variant") => settings.strength = Some(Strength::Tertiary),
        Some("accent") => settings.strength = Some(Strength::Secondary),
        Some("base") => settings.strength = Some(Strength::Primary),
        Some("case") => {
            settings.strength = Some(Strength::Primary);
            settings.case_level = Some(CaseLevel::On);
        }
        Some(other) => return Err(wrong("sensitivity", other)),
    }

    if punctuation {
        settings.alternate_handling = Some(AlternateHandling::Shifted);
    }

    let made = Rc::new(
        Collator::try_new(preferences, settings)
            .map_err(|_| "Incorrect locale information provided")?,
    );

    COLLATORS.with_borrow_mut(|collators| {
        if collators.len() == 8 {
            collators.remove(0);
        }
        collators.push((key, made.clone()));
    });

    Ok(made)
}

/// The methods of texts.
const STRING_METHODS: &[&str] = &[
    "at",
    "charAt",
    "charCodeAt",
    "concat",
    "endsWith",
    "includes",
    "indexOf",
    "lastIndexOf",
    "localeCompare",
    "padEnd",
    "padStart",
    "repeat",
    "replace",
    "replaceAll",
    "slice",
    "split",
    "startsWith",
    "substring",
    "toLowerCase",
    "toString",
    "toUpperCase",
    "trim",
    "trimEnd",
    "trimStart",
];

/// The methods of lists.
const ARRAY_METHODS: &[&str] = &[
    "at",
    "concat",
    "every",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flat",
    "flatMap",
    "forEach",
    "includes",
    "indexOf",
    "join",
    "lastIndexOf",
    "map",
    "pop",
    "push",
    "reduce",
    "reverse",
    "shift",
    "slice",
    "some",
    "sort",
    "toString",
    "unshift",
];

/// The value has this method.
pub(crate) fn has(object: &Value, name: &str) -> bool {
    match object {
        Value::String(_) | Value::Safe(_) => STRING_METHODS.contains(&name),
        Value::Array(_) => ARRAY_METHODS.contains(&name),
        Value::Number(_) => matches!(name, "toFixed" | "toString"),
        Value::Bool(_) => name == "toString",
        Value::Object(object) => props::is_props(object) && props::METHODS.contains(&name),
        _ => false,
    }
}

/// Call a method of a value. [`has`] says which ones exist.
pub(crate) fn call(
    object: &Value,
    name: &str,
    arguments: Vec<Value>,
    budget: &mut Budget,
) -> Result<Value> {
    if let Some(values) = props::values(object) {
        return props::call(object, &values, name, arguments, budget);
    }

    match object {
        Value::String(text) | Value::Safe(text) => match name {
            "replace" | "replaceAll" => replace(text, name == "replaceAll", &arguments, budget),
            _ => string(text, name, &arguments, budget),
        },
        // The methods that call functions do not go through the large `array`, so a
        // function that calls itself through them uses less of the stack.
        Value::Array(_) => {
            let function = arguments.first().cloned().unwrap_or_default();

            match name {
                "every" | "some" | "find" | "findIndex" | "findLast" | "findLastIndex"
                | "filter" | "map" | "forEach" | "flatMap" => each(object, name, &function, budget),
                "reduce" => reduce(object, &arguments, budget),
                "sort" => sort_list(object, &function, budget),
                _ => array(object, name, arguments, budget),
            }
        }
        Value::Number(number) => match name {
            "toFixed" => {
                let digits = integer(arguments.first(), 0.0);

                if !(0.0..=100.0).contains(&digits) {
                    return Err("toFixed() digits argument must be between 0 and 100".into());
                }

                Ok(Value::string(to_fixed(number.float(), digits as usize)))
            }
            _ => match arguments
                .first()
                .filter(|radix| !matches!(radix, Value::Undefined))
            {
                None => Ok(Value::string(number.to_js_string())),
                Some(radix) => {
                    let radix = integer(Some(radix), 10.0);

                    if !(2.0..=36.0).contains(&radix) {
                        return Err("toString() radix must be between 2 and 36".into());
                    }

                    Ok(Value::string(to_radix(number.float(), radix as u32)))
                }
            },
        },
        Value::Bool(value) => Ok(Value::string(value.to_string())),
        _ => Err(format!("{name} is not a function")),
    }
}

/// An argument as an integer, as JavaScript reads a position: `NaN` is 0.
fn integer(value: Option<&Value>, default: f64) -> f64 {
    match value {
        None | Some(Value::Undefined) => default,
        Some(value) => {
            let number = value.to_number();

            if number.is_nan() { 0.0 } else { number.trunc() }
        }
    }
}

/// A position from the start, where a negative one counts from the end: `slice(-2)`.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn relative(value: Option<&Value>, default: f64, length: usize) -> usize {
    let length = length as f64;
    let position = integer(value, default);
    let position = if position < 0.0 {
        (length + position).max(0.0)
    } else {
        position.min(length)
    };

    position as usize
}

/// A position clamped between 0 and the length, as `substring` reads it.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn clamped(value: Option<&Value>, default: f64, length: usize) -> usize {
    integer(value, default).clamp(0.0, length as f64) as usize
}

/// The text of the UTF-16 unit at an index, as `text[index]`.
pub(crate) fn unit_at(text: &str, index: usize) -> Option<String> {
    if text.is_ascii() {
        return text.get(index..=index).map(str::to_string);
    }

    unit_of(text, index)
}

/// The text of the UTF-16 unit at an index of a text out of ASCII, found from its start.
pub(crate) fn unit_of(text: &str, index: usize) -> Option<String> {
    text.encode_utf16()
        .nth(index)
        .map(|unit| String::from_utf16_lossy(&[unit]))
}

/// The UTF-16 index of a byte index of a text.
fn units_before(text: &str, byte: usize) -> usize {
    text.get(..byte)
        .map_or(0, |before| before.encode_utf16().count())
}

/// The byte index of a UTF-16 index, at the next whole character.
fn byte_at(text: &str, unit: usize) -> usize {
    let mut units = 0;

    for (byte, char) in text.char_indices() {
        if units >= unit {
            return byte;
        }
        units += char.len_utf16();
    }

    text.len()
}

/// The byte index of a UTF-16 index, at the start of the character that holds it.
fn byte_before(text: &str, unit: usize) -> usize {
    let mut units = 0;

    for (byte, char) in text.char_indices() {
        units += char.len_utf16();

        if units > unit {
            return byte;
        }
    }

    text.len()
}

/// Repeat a text up to a length, as `padStart` fills: `'ab'` to 5 is `aba`.
fn fill(filler: &str, length: usize) -> String {
    let units: Vec<u16> = filler.encode_utf16().cycle().take(length).collect();

    String::from_utf16_lossy(&units)
}

fn string(text: &str, name: &str, arguments: &[Value], budget: &mut Budget) -> Result<Value> {
    let argument = |index: usize| arguments.get(index);
    let text_argument = |index: usize| {
        arguments
            .get(index)
            .map(Value::to_js_string)
            .unwrap_or_else(|| "undefined".into())
    };
    let length = || text.encode_utf16().count();

    budget.charge(text.len() / TEXT_STEP)?;

    Ok(match name {
        "at" => {
            let index = integer(argument(0), 0.0);
            let units = length() as f64;
            let index = if index < 0.0 { units + index } else { index };

            if index < 0.0 || index >= units {
                Value::Undefined
            } else {
                unit_at(text, index as usize).map_or(Value::Undefined, Value::string)
            }
        }
        "charAt" => {
            let index = integer(argument(0), 0.0);

            if index < 0.0 {
                Value::string("")
            } else {
                Value::string(unit_at(text, index as usize).unwrap_or_default())
            }
        }
        "charCodeAt" => {
            let index = integer(argument(0), 0.0);
            let unit = (index >= 0.0)
                .then(|| text.encode_utf16().nth(index as usize))
                .flatten();

            unit.map_or(Value::number(f64::NAN), |unit| Value::from(i64::from(unit)))
        }
        "concat" => {
            let mut joined = text.to_string();

            for argument in arguments {
                joined.push_str(&argument.to_js_string());
                budget.text(joined.len())?;
            }

            Value::string(joined)
        }
        "endsWith" if matches!(argument(1), None | Some(Value::Undefined)) => {
            Value::Bool(text.ends_with(text_argument(0).as_str()))
        }
        "endsWith" => {
            let unit = clamped(argument(1), f64::INFINITY, length());
            let end = byte_before(text, unit);
            let search = text_argument(0);

            // An end in the middle of a character leaves half of it, which only "" ends.
            Value::Bool(if units_before(text, end) == unit {
                text[..end].ends_with(search.as_str())
            } else {
                search.is_empty()
            })
        }
        "startsWith" if matches!(argument(1), None | Some(Value::Undefined)) => {
            Value::Bool(text.starts_with(text_argument(0).as_str()))
        }
        "startsWith" => {
            let unit = clamped(argument(1), 0.0, length());
            let start = byte_at(text, unit);
            let search = text_argument(0);

            // A start in the middle of a character leaves half of it, which only "" starts.
            Value::Bool(if units_before(text, start) == unit {
                text[start..].starts_with(search.as_str())
            } else {
                search.is_empty()
            })
        }
        "includes" => {
            let start = byte_at(text, clamped(argument(1), 0.0, length()));

            Value::Bool(text[start..].contains(text_argument(0).as_str()))
        }
        "indexOf" => {
            let unit = clamped(argument(1), 0.0, length());
            let search = text_argument(0);

            // "" is found where the search starts, even in the middle of a character.
            if search.is_empty() {
                return Ok(Value::from(unit));
            }

            let start = byte_at(text, unit);
            let found = text[start..].find(search.as_str());

            found.map_or(Value::from(-1_i64), |byte| {
                Value::from(units_before(text, start + byte))
            })
        }
        "lastIndexOf" => {
            let search = text_argument(0);
            // A position that is not a number is the end, as `NaN` is in JavaScript.
            let start = match argument(1).map(Value::to_number) {
                Some(number) if !number.is_nan() => clamped(argument(1), 0.0, length()),
                _ => length(),
            };

            if search.is_empty() {
                return Ok(Value::from(start));
            }

            // A match that starts at `start` at most ends before this byte.
            let end = text.floor_char_boundary(byte_before(text, start) + search.len());
            let found = text[..end].rfind(search.as_str());

            found.map_or(Value::from(-1_i64), |byte| {
                Value::from(units_before(text, byte))
            })
        }
        "localeCompare" => {
            let other = text_argument(0);

            budget.charge(other.len() / TEXT_STEP)?;

            let order = match (argument(1), argument(2)) {
                (None | Some(Value::Undefined), None | Some(Value::Undefined)) => {
                    match &*COLLATOR {
                        Some(collator) => collator.compare(text, &other),
                        None => text.encode_utf16().cmp(other.encode_utf16()),
                    }
                }
                (locales, options) => collator(locales, options)?.compare(text, &other),
            };

            Value::from(match order {
                Ordering::Less => -1_i64,
                Ordering::Equal => 0,
                Ordering::Greater => 1,
            })
        }
        "padStart" | "padEnd" => {
            let target = integer(argument(0), 0.0);
            let filler = match argument(1) {
                None | Some(Value::Undefined) => " ".to_string(),
                Some(value) => value.to_js_string(),
            };
            let missing = (target - length() as f64).max(0.0);

            if missing == 0.0 || filler.is_empty() {
                return Ok(Value::string(text));
            }

            budget.text(text.len() + missing as usize)?;

            let padding = fill(&filler, missing as usize);

            Value::string(if name == "padStart" {
                padding + text
            } else {
                text.to_string() + &padding
            })
        }
        "repeat" => {
            let count = integer(argument(0), 0.0);

            if count < 0.0 || count.is_infinite() {
                return Err(format!("Invalid count value: {}", float_to_string(count)));
            }

            budget.text((text.len() as f64 * count) as usize)?;

            Value::string(text.repeat(count as usize))
        }
        "slice" => {
            let units: Vec<u16> = text.encode_utf16().collect();
            let start = relative(argument(0), 0.0, units.len());
            let end = relative(argument(1), units.len() as f64, units.len());

            Value::string(String::from_utf16_lossy(
                units.get(start..end.max(start)).unwrap_or_default(),
            ))
        }
        "substring" => {
            let units: Vec<u16> = text.encode_utf16().collect();
            let start = clamped(argument(0), 0.0, units.len());
            let end = clamped(argument(1), units.len() as f64, units.len());
            let (start, end) = if start > end {
                (end, start)
            } else {
                (start, end)
            };

            Value::string(String::from_utf16_lossy(&units[start..end]))
        }
        "split" => {
            // The limit as JavaScript reads it: a whole number of 32 bits, so -1 is no limit.
            let limit = match argument(1) {
                None | Some(Value::Undefined) => usize::MAX,
                Some(limit) => {
                    let number = limit.to_number();

                    if number.is_finite() {
                        number.trunc().rem_euclid(4_294_967_296.0) as usize
                    } else {
                        0
                    }
                }
            };
            let parts: Vec<Value> = match argument(0) {
                None | Some(Value::Undefined) => {
                    vec![Value::string(text)].into_iter().take(limit).collect()
                }
                Some(separator) => {
                    let separator = separator.to_js_string();

                    // The most parts it may make, counted before they are made.
                    budget.charge((text.len() / separator.len().max(1)).min(limit))?;

                    if separator.is_empty() {
                        text.chars()
                            .map(|char| Value::string(char.to_string()))
                            .take(limit)
                            .collect()
                    } else {
                        text.split(separator.as_str())
                            .map(Value::string)
                            .take(limit)
                            .collect()
                    }
                }
            };

            Value::array(parts)
        }
        "toLowerCase" => Value::string(text.to_lowercase()),
        "toUpperCase" => Value::string(text.to_uppercase()),
        "trim" => Value::string(text.trim_matches(super::number::is_js_space)),
        "trimStart" => Value::string(text.trim_start_matches(super::number::is_js_space)),
        "trimEnd" => Value::string(text.trim_end_matches(super::number::is_js_space)),
        _ => Value::string(text),
    })
}

/// `text.replace(pattern, replacement)` and `replaceAll`, with a text as the pattern.
#[inline(never)]
fn replace(text: &str, all: bool, arguments: &[Value], budget: &mut Budget) -> Result<Value> {
    budget.charge(text.len() / TEXT_STEP)?;

    let pattern = arguments
        .first()
        .map(Value::to_js_string)
        .unwrap_or_else(|| "undefined".into());
    let replacement = arguments.get(1).cloned().unwrap_or_default();
    let mut result = String::new();
    let mut last = 0;

    let matches: Vec<usize> = if pattern.is_empty() {
        let positions: Vec<usize> = text
            .char_indices()
            .map(|(byte, _)| byte)
            .chain([text.len()])
            .collect();

        if all { positions } else { vec![0] }
    } else if all {
        text.match_indices(pattern.as_str())
            .map(|(byte, _)| byte)
            .collect()
    } else {
        text.find(pattern.as_str()).into_iter().collect()
    };

    for byte in matches {
        result.push_str(&text[last..byte]);

        let piece = match &replacement {
            Value::Function(function) => {
                let offset = Value::from(units_before(text, byte));
                let arguments = vec![Value::string(pattern.as_str()), offset, Value::string(text)];

                call_function(function, arguments, budget)?.to_js_string()
            }
            other => expand(
                &other.to_js_string(),
                &pattern,
                &text[..byte],
                &text[byte + pattern.len()..],
            ),
        };

        result.push_str(&piece);
        budget.text(result.len())?;
        last = byte + pattern.len();
    }

    result.push_str(&text[last..]);

    Ok(Value::string(result))
}

/// The replacement of `replace`, with `$$`, `$&`, `` $` `` and `$'`.
fn expand(replacement: &str, matched: &str, before: &str, after: &str) -> String {
    let mut result = String::new();
    let mut chars = replacement.chars().peekable();

    while let Some(char) = chars.next() {
        if char != '$' {
            result.push(char);
            continue;
        }

        match chars.peek() {
            Some('$') => result.push('$'),
            Some('&') => result.push_str(matched),
            Some('`') => result.push_str(before),
            Some('\'') => result.push_str(after),
            _ => {
                result.push('$');
                continue;
            }
        }

        chars.next();
    }

    result
}

/// The items of a list, read once: a function may change the list while it runs.
fn items(list: &Value) -> Vec<Value> {
    match list {
        Value::Array(items) => items.borrow().to_vec(),
        _ => Vec::new(),
    }
}

/// The methods that call a function for each item, as `map` and `find`.
#[inline(never)]
fn each(list: &Value, name: &str, function: &Value, budget: &mut Budget) -> Result<Value> {
    // As JavaScript: up to the length it had at the start, each item as it is when reached,
    // with no copy of the list.
    let length = items_len(list);
    let order: Box<dyn Iterator<Item = usize>> = match name.starts_with("findLast") {
        true => Box::new((0..length).rev()),
        false => Box::new(0..length),
    };
    let mut results = Vec::new();

    for index in order {
        let item = match list {
            Value::Array(cell) => cell.borrow().get(index).cloned(),
            _ => None,
        };
        // An item that left the list is skipped, as JavaScript: `find()` reads it as
        // `undefined`, and `map()` leaves a hole.
        let item = match (item, name) {
            (Some(item), _) => item,
            (None, "find" | "findLast" | "findIndex" | "findLastIndex") => Value::Undefined,
            (None, "map") => {
                results.push(Value::Undefined);

                continue;
            }
            (None, _) => continue,
        };
        let item = &item;
        let result = callback(function, item, index, list, budget)?;

        match name {
            "every" if !result.truthy() => return Ok(Value::Bool(false)),
            "some" if result.truthy() => return Ok(Value::Bool(true)),
            "find" | "findLast" if result.truthy() => return Ok(item.clone()),
            "findIndex" | "findLastIndex" if result.truthy() => {
                return Ok(Value::from(index));
            }
            "filter" if result.truthy() => results.push(item.clone()),
            "map" => results.push(result),
            "flatMap" => match &result {
                Value::Array(_) => results.extend(items(&result)),
                _ => results.push(result),
            },
            _ => {}
        }
    }

    Ok(match name {
        "every" => Value::Bool(true),
        "some" => Value::Bool(false),
        "findIndex" | "findLastIndex" => Value::from(-1_i64),
        "filter" | "map" | "flatMap" => Value::array(results),
        _ => Value::Undefined,
    })
}

/// `list.reduce(function, initial)`.
#[inline(never)]
fn reduce(list: &Value, arguments: &[Value], budget: &mut Budget) -> Result<Value> {
    let function = arguments.first().cloned().unwrap_or_default();

    budget.charge(items_len(list) / 16)?;

    let mut values = items(list).into_iter().enumerate();
    let mut accumulator = match arguments.get(1) {
        Some(initial) => initial.clone(),
        None => match values.next() {
            Some((_, first)) => first,
            None => return Err("Reduce of empty array with no initial value".into()),
        },
    };

    for (index, item) in values {
        let Value::Function(function) = &function else {
            return Err(format!("{} is not a function", function.to_js_string()));
        };
        let arguments = vec![accumulator, item, Value::from(index), list.clone()];

        accumulator = call_function(function, arguments, budget)?;
    }

    Ok(accumulator)
}

/// `list.sort(function)`, which sorts the list itself.
#[inline(never)]
fn sort_list(list: &Value, function: &Value, budget: &mut Budget) -> Result<Value> {
    let Value::Array(cell) = list else {
        return Ok(list.clone());
    };
    let sorted = sort(items(list), function, budget)?;

    *cell.borrow_mut() = super::value::Items(sorted);

    Ok(list.clone())
}

/// The number of items of a list.
fn items_len(list: &Value) -> usize {
    match list {
        Value::Array(items) => items.borrow().len(),
        _ => 0,
    }
}

/// Call `callback(item, index, list)`.
fn callback(
    function: &Value,
    item: &Value,
    index: usize,
    list: &Value,
    budget: &mut Budget,
) -> Result<Value> {
    match function {
        Value::Function(function) => call_function(
            function,
            vec![item.clone(), Value::from(index), list.clone()],
            budget,
        ),
        other => Err(format!("{} is not a function", other.to_js_string())),
    }
}

#[allow(clippy::too_many_lines)]
/// The steps of looking for a text in a list, more than the one for each item: one for each 32
/// bytes of the text, compared with each item.
fn compared(list: &Value, search: &Value) -> usize {
    let length = match search {
        Value::String(text) | Value::Safe(text) => text.len() / 32,
        _ => 0,
    };

    items_len(list).saturating_mul(length)
}

fn array(list: &Value, name: &str, arguments: Vec<Value>, budget: &mut Budget) -> Result<Value> {
    let Value::Array(cell) = list else {
        return Err(format!("{name} is not a function"));
    };
    let argument = |index: usize| arguments.get(index);
    let length = cell.borrow().len();

    // A method goes through the items of its list, or copies them.
    budget.charge(length)?;

    Ok(match name {
        "at" => {
            let index = integer(argument(0), 0.0);
            let index = if index < 0.0 {
                length as f64 + index
            } else {
                index
            };

            if index < 0.0 {
                Value::Undefined
            } else {
                cell.borrow()
                    .get(index as usize)
                    .cloned()
                    .unwrap_or_default()
            }
        }
        "concat" => {
            let mut joined = items(list);

            for argument in &arguments {
                match argument {
                    Value::Array(_) => joined.extend(items(argument)),
                    other => joined.push(other.clone()),
                }
            }

            budget.charge(joined.len())?;

            Value::array(joined)
        }
        "flat" => {
            let depth = integer(argument(0), 1.0).clamp(0.0, 32.0) as usize;
            let mut flat = Vec::new();

            flatten(&items(list), depth, &mut flat, budget)?;

            Value::array(flat)
        }
        "includes" => {
            let search = argument(0).cloned().unwrap_or_default();

            budget.charge(compared(list, &search))?;

            let items = cell.borrow();
            let start = relative(argument(1), 0.0, items.len());
            let found = items[start..].iter().any(|item| match (item, &search) {
                (Value::Number(left), Value::Number(right)) => {
                    same_number(left.float(), right.float())
                        || (left.float().is_nan() && right.float().is_nan())
                }
                (left, right) => left.strict_equals(right),
            });

            Value::Bool(found)
        }
        "indexOf" | "lastIndexOf" => {
            let search = argument(0).cloned().unwrap_or_default();

            budget.charge(compared(list, &search))?;

            let items = cell.borrow();
            let length = items.len() as f64;
            // As JavaScript: `indexOf` starts at its second argument, and `lastIndexOf` goes
            // back from it. A negative one counts from the end.
            let mut indexes: Box<dyn Iterator<Item = (usize, &Value)>> = if name == "indexOf" {
                let start = relative(argument(1), 0.0, items.len());

                Box::new(items.iter().enumerate().skip(start))
            } else {
                let from = integer(argument(1), length - 1.0);
                let last = if from < 0.0 {
                    length + from
                } else {
                    from.min(length - 1.0)
                };
                let take = if last < 0.0 { 0 } else { last as usize + 1 };

                Box::new(items.iter().enumerate().take(take).rev())
            };

            indexes
                .find(|(_, item)| item.strict_equals(&search))
                .map_or(Value::from(-1_i64), |(index, _)| Value::from(index))
        }
        "join" | "toString" => {
            let separator = match argument(0) {
                Some(value) if name == "join" && !matches!(value, Value::Undefined) => {
                    value.to_js_string()
                }
                _ => ",".into(),
            };
            let mut joined = String::new();

            for (index, item) in items(list).iter().enumerate() {
                budget.charge(separator.len() / TEXT_STEP)?;

                if index > 0 {
                    joined.push_str(&separator);
                }

                if !item.is_nullish() {
                    joined.push_str(&item.to_js_string());
                }

                budget.text(joined.len())?;
            }

            Value::string(joined)
        }
        "pop" => cell.borrow_mut().pop().unwrap_or_default(),
        "shift" => {
            let mut items = cell.borrow_mut();

            if items.is_empty() {
                Value::Undefined
            } else {
                items.remove(0)
            }
        }
        "push" | "unshift" => {
            let mut items = cell.borrow_mut();

            budget.charge(arguments.len())?;

            if name == "push" {
                items.extend(arguments);
            } else {
                items.splice(0..0, arguments);
            }

            Value::from(items.len())
        }
        "reverse" => {
            cell.borrow_mut().reverse();
            list.clone()
        }
        "slice" => {
            let start = relative(argument(0), 0.0, length);
            let end = relative(argument(1), length as f64, length);
            let items = cell.borrow();

            Value::array(
                items
                    .get(start..end.max(start))
                    .map(<[Value]>::to_vec)
                    .unwrap_or_default(),
            )
        }
        _ => Value::Undefined,
    })
}

fn flatten(
    items: &[Value],
    depth: usize,
    flat: &mut Vec<Value>,
    budget: &mut Budget,
) -> Result<()> {
    budget.charge(items.len())?;

    for item in items {
        match item {
            Value::Array(inner) if depth > 0 => {
                let inner = inner.borrow().to_vec();

                flatten(&inner, depth - 1, flat, budget)?;
            }
            other => flat.push(other.clone()),
        }
    }

    Ok(())
}

/// Sort as JavaScript does, stable, by a function or by the texts of the items, with
/// `undefined` at the end. A function that is not consistent gives some order, never a
/// failure.
fn sort(items: Vec<Value>, function: &Value, budget: &mut Budget) -> Result<Vec<Value>> {
    let (mut defined, undefined): (Vec<Value>, Vec<Value>) = items
        .into_iter()
        .partition(|item| !matches!(item, Value::Undefined));

    budget.charge(defined.len())?;

    let order = |left: &Value, right: &Value, budget: &mut Budget| -> Result<bool> {
        match function {
            Value::Function(function) => {
                let result = call_function(function, vec![left.clone(), right.clone()], budget)?;

                Ok(result.to_number() > 0.0)
            }
            Value::Undefined => Ok(compare(
                &Value::string(left.to_js_string()),
                &Value::string(right.to_js_string()),
            ) == Some(Ordering::Greater)),
            other => Err(format!(
                "The comparison function must be either a function or undefined: {}",
                other.to_js_string()
            )),
        }
    };

    // A merge sort, which asks the order of two items only O(n log n) times.
    let mut width = 1;

    while width < defined.len() {
        let mut merged = Vec::with_capacity(defined.len());
        let mut start = 0;

        while start < defined.len() {
            let middle = (start + width).min(defined.len());
            let end = (start + 2 * width).min(defined.len());
            let (mut left, mut right) = (start, middle);

            while left < middle && right < end {
                if order(&defined[left], &defined[right], budget)? {
                    merged.push(defined[right].clone());
                    right += 1;
                } else {
                    merged.push(defined[left].clone());
                    left += 1;
                }
            }

            merged.extend_from_slice(&defined[left..middle]);
            merged.extend_from_slice(&defined[right..end]);
            start = end;
        }

        defined = merged;
        width *= 2;
    }

    defined.extend(undefined);

    Ok(defined)
}

/// A number in a base, as `(255).toString(16)` is `ff`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_radix(value: f64, radix: u32) -> String {
    if radix == 10 || !value.is_finite() {
        return float_to_string(value);
    }

    // The steps of V8, so the digits are the same: the fraction stops at the precision of
    // the number, and its last digit is rounded.
    let digit = |value: u32| std::char::from_digit(value, radix).unwrap_or('0');
    let base = f64::from(radix);
    let magnitude = value.abs();
    let mut whole = magnitude.floor();
    let mut fraction = magnitude - whole;
    let next = f64::from_bits(magnitude.to_bits() + 1);
    let mut delta = (0.5 * (next - magnitude)).max(f64::from_bits(1));
    let mut decimals: Vec<u32> = Vec::new();

    if fraction >= delta {
        loop {
            fraction *= base;
            delta *= base;

            let unit = fraction as u32;

            decimals.push(unit);
            fraction -= f64::from(unit);

            if (fraction > 0.5 || (fraction == 0.5 && unit & 1 == 1)) && fraction + delta > 1.0 {
                // Round up, carrying over the digits already written.
                loop {
                    match decimals.pop() {
                        None => {
                            whole += 1.0;
                            break;
                        }
                        Some(last) if last + 1 < radix => {
                            decimals.push(last + 1);
                            break;
                        }
                        Some(_) => {}
                    }
                }
                break;
            }

            if fraction < delta {
                break;
            }
        }
    }

    // The digits below the precision of the number are zeros.
    let mut integer = Vec::new();

    while whole / base >= 9_007_199_254_740_992.0 {
        whole /= base;
        integer.push('0');
    }

    loop {
        let remainder = whole % base;

        integer.push(digit(remainder as u32));
        whole = (whole - remainder) / base;

        if whole <= 0.0 {
            break;
        }
    }

    let mut text: String = if value < 0.0 {
        "-".into()
    } else {
        String::new()
    };

    text.extend(integer.iter().rev());

    if !decimals.is_empty() {
        text.push('.');
        text.extend(decimals.into_iter().map(digit));
    }

    text
}
