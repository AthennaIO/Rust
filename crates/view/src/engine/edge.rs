//! The globals of Edge, as `truncate()` and `html.escape()`, ports of `@poppinss/string`
//! 1.7.2 (MIT, Harminder Virk) and of the packages it uses: `bytes`, `@lukeed/ms` and
//! `pluralize`. Only plain functions over values: nothing reads the process, the files or
//! the network.
//!
//! A helper given a value of another type fails with its own message, without the value,
//! where Edge fails with the error of JavaScript.

use std::sync::Arc;

use athenna_common::Str;

use super::attributes::{attributes, class_names};
use super::case;
use super::escape;
use super::eval::{Budget, Function, Result};
use super::globals::{parse_int, stringify};
use super::inspect::inspect;
use super::number::{float_to_string, to_fixed};
use super::truncate::truncatise;
use super::value::Value;

/// The global of Edge with this name.
pub(crate) fn global(name: &str) -> Option<Value> {
    Some(match name {
        "nl2br" => Function::native("nl2br", |arguments| Ok(nl2br(&first(&arguments)))),
        "inspect" => Function::metered("inspect", |arguments, budget| {
            Ok(Value::Safe(inspect(&first(&arguments), budget)?.into()))
        }),
        "truncate" => Function::native("truncate", |arguments| {
            shorten("truncate", &arguments, false)
        }),
        "excerpt" => Function::native("excerpt", |arguments| shorten("excerpt", &arguments, true)),
        "html" => object([
            ("escape", Function::native("escape", html_escape)),
            (
                "safe",
                Function::native("htmlSafe", |arguments| {
                    Ok(Value::Safe(first(&arguments).to_js_string().into()))
                }),
            ),
            (
                "classNames",
                Function::metered("classNames", |arguments, budget| {
                    Ok(Value::string(class_names(&arguments, budget)?))
                }),
            ),
            ("attrs", Function::metered("attrs", html_attributes)),
        ]),
        "js" => object([("stringify", Function::metered("stringify", js_stringify))]),
        "camelCase" => text_case("camelCase", case::camel_case),
        "snakeCase" => text_case("snakeCase", case::snake_case),
        "pascalCase" => text_case("pascalCase", case::pascal_case),
        "capitalCase" => text_case("capitalCase", case::capital_case),
        "sentenceCase" => text_case("sentenceCase", case::sentence_case),
        "noCase" => text_case("noCase", case::no_case),
        "titleCase" => text_case("titleCase", case::title_case),
        "dashCase" => Function::native("dashCase", |arguments| {
            let text = text("dashCase", &arguments)?;
            let capitalize = option(arguments.get(1), "capitalize").truthy();

            Ok(Value::string(case::dash_case(&text, capitalize)))
        }),
        "dotCase" => Function::native("dotCase", |arguments| {
            let text = text("dotCase", &arguments)?;
            let lower = option(arguments.get(1), "lowerCase").truthy();

            Ok(Value::string(case::dot_case(&text, lower)))
        }),
        "pluralize" => Function::native("pluralize", pluralize),
        "sentence" => Function::native("sentence", sentence),
        "prettyMs" => Function::native("format", |arguments| {
            let long = arguments.get(1).is_some_and(Value::truthy);

            Ok(Value::string(pretty_ms(&first(&arguments), long)))
        }),
        "toMs" => Function::native("parse", to_ms),
        "prettyBytes" => Function::native("format", pretty_bytes),
        "toBytes" => Function::native("parse", to_bytes),
        "ordinal" => Function::native("ordinal", ordinal),
        _ => return None,
    })
}

/// An object with these functions.
fn object<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::object(
        entries
            .into_iter()
            .map(|(key, value)| (Arc::from(key), value))
            .collect(),
    )
}

/// The first argument, `undefined` without one.
fn first(arguments: &[Value]) -> Value {
    arguments.first().cloned().unwrap_or_default()
}

/// What a value is, for an error that must not show the value.
fn kind(value: &Value) -> &'static str {
    match value {
        Value::Undefined => "undefined",
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a text",
        Value::Array(_) => "a list",
        Value::Function(_) => "a function",
        Value::Object(_) | Value::Safe(_) | Value::Promise(_) => "an object",
    }
}

/// The text a helper takes as its first argument.
fn text(name: &str, arguments: &[Value]) -> Result<Arc<str>> {
    match arguments.first() {
        Some(Value::String(text)) => Ok(text.clone()),
        other => Err(format!(
            "{name}() needs a text, not {}",
            kind(other.unwrap_or(&Value::Undefined))
        )),
    }
}

/// A helper that changes the case of a text.
fn text_case(name: &'static str, change: fn(&str) -> String) -> Value {
    Function::native(name, move |arguments| {
        Ok(Value::string(change(&text(name, &arguments)?)))
    })
}

/// `options.key` of an object of options, `undefined` for anything else.
fn option(options: Option<&Value>, key: &str) -> Value {
    match options {
        Some(Value::Object(object)) => object.borrow().0.get(key).cloned().unwrap_or_default(),
        _ => Value::Undefined,
    }
}

/// The text of an option when it is true, as `options.key || ""` reads it.
fn truthy_text(value: &Value) -> String {
    match value.truthy() {
        true => value.to_js_string(),
        false => String::new(),
    }
}

/// `nl2br()`: each break of line as `<br>`. A false value gives `undefined`.
fn nl2br(value: &Value) -> Value {
    if !value.truthy() {
        return Value::Undefined;
    }

    let text = value.to_js_string();
    let mut written = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();

    while let Some(char) = chars.next() {
        match (char, chars.peek()) {
            ('\r', Some('\n')) | ('\n', Some('\r')) => {
                chars.next();
                written.push_str("<br>");
            }
            ('\r' | '\n', _) => written.push_str("<br>"),
            (other, _) => written.push(other),
        }
    }

    Value::string(written)
}

/// `truncate()` and `excerpt()`: the text cut after a count of characters, 20 by default,
/// at the end of a word unless `strict`.
fn shorten(name: &str, arguments: &[Value], strip: bool) -> Result<Value> {
    let text = match arguments.first() {
        Some(Value::String(text)) => text.clone(),
        Some(value) if value.truthy() => {
            return Err(format!("{name}() needs a text, not {}", kind(value)));
        }
        _ => return Ok(Value::string("")),
    };
    let length = match arguments.get(1) {
        None | Some(Value::Undefined) => 20.0,
        Some(Value::Number(number)) => number.float(),
        Some(_) => 50.0,
    };
    let options = arguments.get(2);
    let complete_words = match option(options, "completeWords") {
        Value::Undefined => Value::Bool(!option(options, "strict").truthy()),
        value => value,
    };
    let strict = !matches!(complete_words, Value::Bool(true));
    let suffix = match option(options, "suffix") {
        Value::String(suffix) => suffix.to_string(),
        _ => "...".to_string(),
    };

    Ok(Value::string(truncatise(
        &text, length, strict, strip, &suffix,
    )))
}

/// `html.escape()`: a text escaped for HTML, or the text of a safe value as it is.
fn html_escape(arguments: Vec<Value>) -> Result<Value> {
    Ok(match first(&arguments) {
        Value::Safe(text) => Value::String(text),
        value => Value::string(escape(&value.to_js_string())),
    })
}

/// `html.attrs()`: the attributes of an object, as `$props.toAttrs()` writes them.
fn html_attributes(arguments: Vec<Value>, budget: &mut Budget) -> Result<Value> {
    let value = first(&arguments);

    if value.is_nullish() {
        return Err("Cannot convert undefined or null to object".into());
    }

    Ok(Value::Safe(attributes(&value, budget)?.into()))
}

/// `js.stringify()`: a value as JSON that is safe inside a `<script>`.
fn js_stringify(arguments: Vec<Value>, budget: &mut Budget) -> Result<Value> {
    let value = first(&arguments);

    if matches!(value, Value::Undefined) {
        return Ok(Value::string("undefined"));
    }

    let Value::String(json) = stringify(vec![value], budget)? else {
        return Err("js.stringify() cannot write a function".into());
    };
    let mut written = String::with_capacity(json.len());

    for char in json.chars() {
        match char {
            '\u{2028}' => written.push_str("\\u2028"),
            '\u{2029}' => written.push_str("\\u2029"),
            '<' => written.push_str("\\u003C"),
            '>' => written.push_str("\\u003E"),
            '/' => written.push_str("\\u002F"),
            other => written.push(other),
        }
    }

    Ok(Value::string(written))
}

/// The plurals `@poppinss/string` adds to `pluralize`, with their endings.
const PLURALS: &[(&str, &str)] = &[
    ("bias", "es"),
    ("canvas", "es"),
    ("cache", "s"),
    ("cliche", "s"),
    ("fez", "zes"),
    ("lens", "es"),
    ("niche", "s"),
    ("quiche", "s"),
    ("veto", "es"),
];

/// `pluralize()`: the plural of a word, or its singular when the count is 1, after the
/// count when `inclusive`.
fn pluralize(arguments: Vec<Value>) -> Result<Value> {
    let word = text("pluralize", &arguments)?;
    let count = arguments.get(1).cloned().unwrap_or_default();
    let one = matches!(&count, Value::Number(number) if number.float() == 1.0);
    let changed = match one {
        true => singular(&word),
        false => plural(&word),
    };

    Ok(Value::string(
        match arguments.get(2).is_some_and(Value::truthy) {
            true => format!("{} {changed}", count.to_js_string()),
            false => changed,
        },
    ))
}

/// The last `count` characters of a word, when they are `ending` without case.
fn ending(word: &str, ending: &str) -> Option<usize> {
    let start = word.char_indices().rev().nth(ending.len() - 1)?.0;

    word[start..].eq_ignore_ascii_case(ending).then_some(start)
}

/// The plural of a word, with the rules `@poppinss/string` adds first.
fn plural(word: &str) -> String {
    for (singular, suffix) in PLURALS.iter().rev() {
        if let Some(start) = ending(word, singular) {
            let matched = &word[start..];

            return format!(
                "{}{}",
                &word[..start],
                restore_case(matched, &format!("{matched}{suffix}"))
            );
        }
    }

    Str::pluralize(word)
}

/// The singular of a word, with the rules `@poppinss/string` adds first.
fn singular(word: &str) -> String {
    for (singular, suffix) in PLURALS.iter().rev() {
        if let Some(start) = ending(word, &format!("{singular}{suffix}")) {
            let matched = &word[start..];

            return format!(
                "{}{}",
                &word[..start],
                restore_case(matched, &matched[..singular.len()])
            );
        }
    }

    Str::singularize(word)
}

/// The case of a word given to a changed word, as `restoreCase()` of `pluralize`.
fn restore_case(word: &str, changed: &str) -> String {
    if word == changed {
        return changed.to_string();
    }

    if word == word.to_lowercase() {
        return changed.to_lowercase();
    }

    if word == word.to_uppercase() {
        return changed.to_uppercase();
    }

    let mut chars = changed.chars();

    match (word.chars().next(), chars.next()) {
        (Some(first), Some(changed)) if first.to_uppercase().eq(std::iter::once(first)) => changed
            .to_uppercase()
            .chain(chars.as_str().to_lowercase().chars())
            .collect(),
        _ => changed.to_lowercase(),
    }
}

/// `sentence()`: the items of a list joined as a sentence of English, `a, b, and c`.
fn sentence(arguments: Vec<Value>) -> Result<Value> {
    let items = match first(&arguments) {
        Value::Array(items) => items.borrow().to_vec(),
        other => return Err(format!("sentence() needs a list, not {}", kind(&other))),
    };
    let options = arguments.get(1);
    let own = |key: &str| match options {
        Some(Value::Object(object)) => object.borrow().0.get(key).cloned(),
        _ => None,
    };

    Ok(match items.as_slice() {
        [] => Value::string(""),
        [item] => item.clone(),
        [first, second] => {
            let pair = match option(options, "pairSeparator") {
                pair if pair.truthy() => pair.to_js_string(),
                _ => " and ".to_string(),
            };

            Value::string(format!(
                "{}{pair}{}",
                first.to_js_string(),
                second.to_js_string()
            ))
        }
        [rest @ .., last] => {
            let separator = match own("separator") {
                Some(Value::Undefined) => ",".to_string(),
                Some(separator) => separator.to_js_string(),
                None => ", ".to_string(),
            };
            let last_separator = own("lastSeparator")
                .map_or_else(|| ", and ".to_string(), |value| value.to_js_string());
            let rest: Vec<String> = rest
                .iter()
                .map(|item| match item.is_nullish() {
                    true => String::new(),
                    false => item.to_js_string(),
                })
                .collect();

            Value::string(format!(
                "{}{last_separator}{}",
                rest.join(&separator),
                last.to_js_string()
            ))
        }
    })
}

/// A second in milliseconds.
const SECOND: f64 = 1e3;
/// A minute in milliseconds.
const MINUTE: f64 = SECOND * 60.0;
/// An hour in milliseconds.
const HOUR: f64 = MINUTE * 60.0;
/// A day in milliseconds.
const DAY: f64 = HOUR * 24.0;
/// A year in milliseconds.
const YEAR: f64 = DAY * 365.25;

/// `ToInt32` of JavaScript, as `value | 0` reads a number.
fn to_int32(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }

    let wrapped = value.trunc().rem_euclid(4_294_967_296.0);

    match wrapped >= 2_147_483_648.0 {
        true => wrapped - 4_294_967_296.0,
        false => wrapped,
    }
}

/// `prettyMs()`: milliseconds as a short time, in the largest unit: `1.5s` is `2s`, or
/// `2 seconds` when `long`.
fn pretty_ms(value: &Value, long: bool) -> String {
    let number = value.to_number();
    let prefix = if number < 0.0 { "-" } else { "" };
    let magnitude = if number < 0.0 { -number } else { number };

    if magnitude < SECOND {
        return format!(
            "{}{}",
            value.to_js_string(),
            if long { " ms" } else { "ms" }
        );
    }

    let (unit, name) = match magnitude {
        _ if magnitude < MINUTE => (SECOND, "second"),
        _ if magnitude < HOUR => (MINUTE, "minute"),
        _ if magnitude < DAY => (HOUR, "hour"),
        _ if magnitude < YEAR => (DAY, "day"),
        _ => (YEAR, "year"),
    };
    let amount = magnitude / unit;
    let amount = match to_int32(amount) == amount {
        true => amount,
        false => to_int32(amount + 0.5),
    };
    let text = float_to_string(amount);

    match long {
        true => format!(
            "{prefix}{text} {name}{}",
            if amount == 1.0 { "" } else { "s" }
        ),
        false => format!("{prefix}{text}{}", &name[..1]),
    }
}

/// `toMs()`: a time as `2 hours` in milliseconds. A number is kept.
fn to_ms(arguments: Vec<Value>) -> Result<Value> {
    match first(&arguments) {
        Value::Number(number) => Ok(Value::Number(number)),
        Value::String(text) => parse_ms(&text.to_lowercase())
            .map(Value::number)
            .ok_or_else(|| "Invalid duration expression".to_string()),
        other => Err(format!(
            "toMs() needs a text or a number, not {}",
            kind(&other)
        )),
    }
}

/// The units of `@lukeed/ms`, each with its spellings, the ones a regex tries first first.
const UNITS: [&[&str]; 7] = [
    &["milliseconds", "millisecond", "msecs", "msec", "ms"],
    &["seconds", "second", "secs", "sec", "s"],
    &["minutes", "minute", "mins", "min", "m"],
    &["hours", "hour", "hrs", "hr", "h"],
    &["days", "day", "d"],
    &["weeks", "week", "wks", "wk", "w"],
    &["years", "year", "yrs", "yr", "y"],
];

/// The milliseconds of a time in lowercase, as `parse()` of `@lukeed/ms`: a number, spaces
/// and units. A time of zero has none.
fn parse_ms(text: &str) -> Option<f64> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    };
    let mut end = usize::from(bytes.first() == Some(&b'-'));
    let whole = digits(end);

    end += whole;

    if bytes.get(end) == Some(&b'.') && digits(end + 1) > 0 {
        end += 1 + digits(end + 1);
    } else if whole == 0 {
        return None;
    }

    let number: f64 = text[..end].parse().ok()?;
    let rest = text[end..].trim_start_matches(' ');
    let units = units(rest, 0)?;

    if number == 0.0 || number.is_nan() {
        return None;
    }

    let found = |index: usize| units.get(index).copied().unwrap_or(false);

    Some(match () {
        () if found(1) => number * SECOND,
        () if found(2) => number * MINUTE,
        () if found(3) => number * HOUR,
        () if found(4) => number * DAY,
        () if found(5) => number * DAY * 7.0,
        () if found(6) => number * YEAR,
        () => number,
    })
}

/// Which units, from `index` on, read the whole of `rest`, in the order a regex tries them.
fn units(rest: &str, index: usize) -> Option<Vec<bool>> {
    let Some(spellings) = UNITS.get(index) else {
        return rest.is_empty().then(Vec::new);
    };

    for spelling in spellings.iter() {
        if let Some(after) = rest.strip_prefix(spelling)
            && let Some(mut found) = units(after, index + 1)
        {
            found.insert(0, true);
            return Some(found);
        }
    }

    let mut found = units(rest, index + 1)?;

    found.insert(0, false);
    Some(found)
}

/// The units of `bytes`, by their names in lowercase.
fn bytes_unit(name: &str) -> Option<f64> {
    Some(match name {
        "b" => 1.0,
        "kb" => 1024.0,
        "mb" => 1_048_576.0,
        "gb" => 1_073_741_824.0,
        "tb" => 1_099_511_627_776.0,
        "pb" => 1_125_899_906_842_624.0,
        _ => return None,
    })
}

/// `prettyBytes()`: bytes in the largest unit, as `1.5KB`. Anything but a finite number
/// gives `null`.
fn pretty_bytes(arguments: Vec<Value>) -> Result<Value> {
    let value = match first(&arguments) {
        Value::Number(number) if number.float().is_finite() => number.float(),
        _ => return Ok(Value::Null),
    };
    let options = arguments.get(1).filter(|options| options.truthy());
    let thousands = truthy_text(&option(options, "thousandsSeparator"));
    let separator = truthy_text(&option(options, "unitSeparator"));
    let places = match option(options, "decimalPlaces") {
        Value::Undefined => 2.0,
        places => match places.to_number() {
            places if places.is_nan() => 0.0,
            places => places.trunc(),
        },
    };

    if !(0.0..=100.0).contains(&places) {
        return Err("toFixed() digits argument must be between 0 and 100".into());
    }

    let fixed = option(options, "fixedDecimals").truthy();
    let asked = truthy_text(&option(options, "unit"));
    let magnitude = value.abs();
    let (unit, divisor) = match bytes_unit(&asked.to_lowercase()) {
        Some(divisor) if !asked.is_empty() => (asked, divisor),
        _ => {
            let unit = ["PB", "TB", "GB", "MB", "KB"]
                .into_iter()
                .find(|unit| bytes_unit(&unit.to_lowercase()).is_some_and(|size| magnitude >= size))
                .unwrap_or("B");

            (
                unit.to_string(),
                bytes_unit(&unit.to_lowercase()).unwrap_or(1.0),
            )
        }
    };
    let mut text = to_fixed(value / divisor, places as usize);

    if !fixed {
        text = without_zeros(text);
    }

    if !thousands.is_empty() {
        text = with_thousands(&text, &thousands);
    }

    Ok(Value::string(format!("{text}{separator}{unit}")))
}

/// The decimals without the zeros at their end, as the regex of `bytes` drops them: all of
/// them when they are zeros, else only when no zero comes before the last ones.
fn without_zeros(mut text: String) -> String {
    let Some(dot) = text.find('.') else {
        return text;
    };
    let decimals = &text[dot + 1..];
    let digits = decimals.trim_end_matches('0');

    if digits.is_empty() {
        text.truncate(dot);
    } else if digits.len() < decimals.len() && !digits.contains('0') {
        text.truncate(dot + 1 + digits.len());
    }

    text
}

/// The whole part of a number with `separator` between its groups of three digits.
fn with_thousands(text: &str, separator: &str) -> String {
    let (whole, decimals) = match text.split_once('.') {
        Some((whole, decimals)) => (whole, Some(decimals)),
        None => (text, None),
    };
    let chars: Vec<char> = whole.chars().collect();
    let mut written = String::with_capacity(text.len() + separator.len() * 4);
    let mut index = 0;

    while index < chars.len() {
        let run = chars[index..]
            .iter()
            .take_while(|char| char.is_ascii_digit())
            .count();

        if run == 0 {
            written.push(chars[index]);
            index += 1;
            continue;
        }

        for (offset, digit) in chars[index..index + run].iter().enumerate() {
            if offset > 0 && (run - offset) % 3 == 0 {
                written.push_str(separator);
            }

            written.push(*digit);
        }

        index += run;
    }

    if let Some(decimals) = decimals {
        written.push('.');
        written.push_str(decimals);
    }

    written
}

/// `toBytes()`: a size as `1.5MB` in bytes. A number is kept, and anything else is `null`.
fn to_bytes(arguments: Vec<Value>) -> Result<Value> {
    let text = match first(&arguments) {
        Value::Number(number) => return Ok(Value::Number(number)),
        Value::String(text) => text,
        _ => return Ok(Value::Null),
    };
    let (number, unit) = match sized(&text) {
        Some(sized) => sized,
        None => (
            parse_int(vec![Value::String(text), Value::number(10.0)])?.to_number(),
            1.0,
        ),
    };

    Ok(match number.is_nan() {
        true => Value::Null,
        false => Value::number((unit * number).floor()),
    })
}

/// A number and its unit, as `1.5 MB`, without case.
fn sized(text: &str) -> Option<(f64, f64)> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    };
    let mut end = usize::from(matches!(bytes.first(), Some(b'-' | b'+')));
    let whole = digits(end);

    if whole == 0 {
        return None;
    }

    end += whole;

    if bytes.get(end) == Some(&b'.') && digits(end + 1) > 0 {
        end += 1 + digits(end + 1);
    }

    let unit = text[end..].trim_start_matches(' ');
    let unit = match unit.len() == 2 && unit.is_ascii() {
        true => bytes_unit(&unit.to_ascii_lowercase()).filter(|size| *size > 1.0)?,
        false => return None,
    };

    Some((text[..end].parse().ok()?, unit))
}

/// `ordinal()`: a number with its ending of English, as `1st` and `22nd`.
fn ordinal(arguments: Vec<Value>) -> Result<Value> {
    let value = first(&arguments);
    let number = match &value {
        Value::String(_) => parse_int(vec![value.clone()])?.to_number(),
        other => other.to_number(),
    }
    .abs();

    if !number.is_finite() {
        return Err("Cannot ordinalize invalid or infinite numbers".into());
    }

    let units = number % 10.0;
    let ending = if (10.0..=20.0).contains(&(number % 100.0)) {
        "th"
    } else if units == 1.0 {
        "st"
    } else if units == 2.0 {
        "nd"
    } else if units == 3.0 {
        "rd"
    } else {
        "th"
    };

    Ok(Value::string(format!("{}{ending}", value.to_js_string())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers_as_int32_of_javascript() {
        assert_eq!(to_int32(1.5), 1.0);
        assert_eq!(to_int32(-1.5), -1.0);
        assert_eq!(to_int32(f64::NAN), 0.0);
        assert_eq!(to_int32(2_147_483_648.0), -2_147_483_648.0);
        assert_eq!(to_int32(4_294_967_297.0), 1.0);
    }

    #[test]
    fn drops_the_zeros_of_decimals_as_bytes() {
        assert_eq!(without_zeros("1.00".into()), "1");
        assert_eq!(without_zeros("1.50".into()), "1.5");
        assert_eq!(without_zeros("1.05".into()), "1.05");
        assert_eq!(without_zeros("1.2030".into()), "1.2030");
        assert_eq!(with_thousands("-1234567.5", ","), "-1,234,567.5");
    }
}
