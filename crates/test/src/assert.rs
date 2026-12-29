//! The asserts that Rust does not have.

use std::fmt::Debug;

use serde::Serialize;
use serde_json::Value;

/// Fail the test unless the value contains the subset.
///
/// Both sides become JSON. Each key of an object in the subset must be in the value, with
/// a value that contains it too. Each item of a list in the subset must match one item of
/// the list of the value, in any order. A message may follow, as in `assert!`.
///
/// # Examples
///
/// ```
/// use athenna_test::prelude::*;
/// use serde_json::json;
///
/// let user = json!({ "name": "Ana", "roles": ["admin", "staff"], "address": { "city": "Lima" } });
///
/// assert_subset!(user, json!({ "name": "Ana", "roles": ["staff"] }));
/// assert_subset!(user, json!({ "address": { "city": "Lima" } }), "the city of {}", "Ana");
/// ```
#[macro_export]
macro_rules! assert_subset {
    ($value:expr, $subset:expr $(,)?) => {
        $crate::__private::subset(&$value, &$subset, ::core::option::Option::None)
    };
    ($value:expr, $subset:expr, $($message:tt)+) => {
        $crate::__private::subset(&$value, &$subset, ::core::option::Option::Some(::std::format!($($message)+)))
    };
}

/// Fail the test if the value contains the subset. See [`assert_subset!`].
///
/// # Examples
///
/// ```
/// use athenna_test::prelude::*;
/// use serde_json::json;
///
/// assert_not_subset!(json!({ "name": "Ana" }), json!({ "name": "Lima" }));
/// ```
#[macro_export]
macro_rules! assert_not_subset {
    ($value:expr, $subset:expr $(,)?) => {
        $crate::__private::not_subset(&$value, &$subset, ::core::option::Option::None)
    };
    ($value:expr, $subset:expr, $($message:tt)+) => {
        $crate::__private::not_subset(&$value, &$subset, ::core::option::Option::Some(::std::format!($($message)+)))
    };
}

/// Fail the test unless the text matches the regular expression.
///
/// # Examples
///
/// ```
/// use athenna_test::prelude::*;
///
/// assert_match!("order 1234", r"^order \d+$");
/// ```
#[macro_export]
macro_rules! assert_match {
    ($text:expr, $pattern:expr $(,)?) => {
        $crate::__private::matches(&$text, $pattern, ::core::option::Option::None)
    };
    ($text:expr, $pattern:expr, $($message:tt)+) => {
        $crate::__private::matches(&$text, $pattern, ::core::option::Option::Some(::std::format!($($message)+)))
    };
}

/// Fail the test if the text matches the regular expression.
///
/// # Examples
///
/// ```
/// use athenna_test::prelude::*;
///
/// assert_not_match!("order 1234", r"^user");
/// ```
#[macro_export]
macro_rules! assert_not_match {
    ($text:expr, $pattern:expr $(,)?) => {
        $crate::__private::not_matches(&$text, $pattern, ::core::option::Option::None)
    };
    ($text:expr, $pattern:expr, $($message:tt)+) => {
        $crate::__private::not_matches(&$text, $pattern, ::core::option::Option::Some(::std::format!($($message)+)))
    };
}

/// Fail the test unless the number is within `delta` of the expected one.
///
/// # Examples
///
/// ```
/// use athenna_test::prelude::*;
///
/// assert_close!(1.5, 1.0, 0.5);
/// assert_close!(10, 9.9, 0.2);
/// ```
#[macro_export]
macro_rules! assert_close {
    ($actual:expr, $expected:expr, $delta:expr $(,)?) => {
        $crate::__private::close(($actual) as f64, ($expected) as f64, ($delta) as f64, ::core::option::Option::None)
    };
    ($actual:expr, $expected:expr, $delta:expr, $($message:tt)+) => {
        $crate::__private::close(($actual) as f64, ($expected) as f64, ($delta) as f64, ::core::option::Option::Some(::std::format!($($message)+)))
    };
}

/// Fail the test if the number is within `delta` of the other one. See [`assert_close!`].
///
/// # Examples
///
/// ```
/// use athenna_test::prelude::*;
///
/// assert_not_close!(2.0, 1.0, 0.5);
/// ```
#[macro_export]
macro_rules! assert_not_close {
    ($actual:expr, $expected:expr, $delta:expr $(,)?) => {
        $crate::__private::not_close(($actual) as f64, ($expected) as f64, ($delta) as f64, ::core::option::Option::None)
    };
    ($actual:expr, $expected:expr, $delta:expr, $($message:tt)+) => {
        $crate::__private::not_close(($actual) as f64, ($expected) as f64, ($delta) as f64, ::core::option::Option::Some(::std::format!($($message)+)))
    };
}

/// Fail the test unless both lists have the same items, in any order. Each item counts
/// as many times as it appears.
///
/// # Examples
///
/// ```
/// use athenna_test::prelude::*;
///
/// assert_same_members!(vec!["Ana", "Lima"], ["Lima", "Ana"]);
/// ```
#[macro_export]
macro_rules! assert_same_members {
    ($actual:expr, $expected:expr $(,)?) => {
        $crate::__private::same_members($actual.as_ref(), $expected.as_ref(), ::core::option::Option::None)
    };
    ($actual:expr, $expected:expr, $($message:tt)+) => {
        $crate::__private::same_members($actual.as_ref(), $expected.as_ref(), ::core::option::Option::Some(::std::format!($($message)+)))
    };
}

/// Fail the test if both lists have the same items. See [`assert_same_members!`].
///
/// # Examples
///
/// ```
/// use athenna_test::prelude::*;
///
/// assert_not_same_members!(vec![1, 2], [1, 3]);
/// ```
#[macro_export]
macro_rules! assert_not_same_members {
    ($actual:expr, $expected:expr $(,)?) => {
        $crate::__private::not_same_members($actual.as_ref(), $expected.as_ref(), ::core::option::Option::None)
    };
    ($actual:expr, $expected:expr, $($message:tt)+) => {
        $crate::__private::not_same_members($actual.as_ref(), $expected.as_ref(), ::core::option::Option::Some(::std::format!($($message)+)))
    };
}

/// Fail the test unless each item of the second list is in the first, in any order.
///
/// # Examples
///
/// ```
/// use athenna_test::prelude::*;
///
/// assert_include_members!(vec!["Ana", "Lima", "Rio"], ["Rio", "Ana"]);
/// ```
#[macro_export]
macro_rules! assert_include_members {
    ($actual:expr, $members:expr $(,)?) => {
        $crate::__private::include_members($actual.as_ref(), $members.as_ref(), ::core::option::Option::None)
    };
    ($actual:expr, $members:expr, $($message:tt)+) => {
        $crate::__private::include_members($actual.as_ref(), $members.as_ref(), ::core::option::Option::Some(::std::format!($($message)+)))
    };
}

/// Fail the test if each item of the second list is in the first. See
/// [`assert_include_members!`].
///
/// # Examples
///
/// ```
/// use athenna_test::prelude::*;
///
/// assert_not_include_members!(vec!["Ana", "Lima"], ["Rio"]);
/// ```
#[macro_export]
macro_rules! assert_not_include_members {
    ($actual:expr, $members:expr $(,)?) => {
        $crate::__private::not_include_members($actual.as_ref(), $members.as_ref(), ::core::option::Option::None)
    };
    ($actual:expr, $members:expr, $($message:tt)+) => {
        $crate::__private::not_include_members($actual.as_ref(), $members.as_ref(), ::core::option::Option::Some(::std::format!($($message)+)))
    };
}

/// What `assert_subset!` runs.
#[doc(hidden)]
#[track_caller]
pub fn subset<V: Serialize + ?Sized, S: Serialize + ?Sized>(
    value: &V,
    subset: &S,
    message: Option<String>,
) {
    let (value, subset) = (json(value), json(subset));

    if !contains(&value, &subset) {
        fail(
            message,
            format!("the value does not contain the subset\n  value: {value}\n  subset: {subset}"),
        );
    }
}

/// What `assert_not_subset!` runs.
#[doc(hidden)]
#[track_caller]
pub fn not_subset<V: Serialize + ?Sized, S: Serialize + ?Sized>(
    value: &V,
    subset: &S,
    message: Option<String>,
) {
    let (value, subset) = (json(value), json(subset));

    if contains(&value, &subset) {
        fail(
            message,
            format!("the value contains the subset\n  value: {value}\n  subset: {subset}"),
        );
    }
}

/// What `assert_match!` runs.
#[doc(hidden)]
#[track_caller]
pub fn matches(text: &dyn AsRef<str>, pattern: &str, message: Option<String>) {
    let text = text.as_ref();

    if !regex(pattern).is_match(text) {
        fail(
            message,
            format!("the text does not match `{pattern}`\n  text: {text:?}"),
        );
    }
}

/// What `assert_not_match!` runs.
#[doc(hidden)]
#[track_caller]
pub fn not_matches(text: &dyn AsRef<str>, pattern: &str, message: Option<String>) {
    let text = text.as_ref();

    if regex(pattern).is_match(text) {
        fail(
            message,
            format!("the text matches `{pattern}`\n  text: {text:?}"),
        );
    }
}

/// What `assert_close!` runs.
#[doc(hidden)]
#[track_caller]
pub fn close(actual: f64, expected: f64, delta: f64, message: Option<String>) {
    let distance = (actual - expected).abs();

    // A `NaN` fails too, as in chai.
    if distance.is_nan() || distance > delta {
        fail(
            message,
            format!("{actual} is not within {delta} of {expected}"),
        );
    }
}

/// What `assert_not_close!` runs.
#[doc(hidden)]
#[track_caller]
pub fn not_close(actual: f64, expected: f64, delta: f64, message: Option<String>) {
    if (actual - expected).abs() <= delta {
        fail(message, format!("{actual} is within {delta} of {expected}"));
    }
}

/// What `assert_same_members!` runs.
#[doc(hidden)]
#[track_caller]
pub fn same_members<T: PartialEq + Debug>(actual: &[T], expected: &[T], message: Option<String>) {
    if !same(actual, expected) {
        fail(
            message,
            format!(
                "the lists do not have the same items\n  list: {actual:?}\n  expected: {expected:?}"
            ),
        );
    }
}

/// What `assert_not_same_members!` runs.
#[doc(hidden)]
#[track_caller]
pub fn not_same_members<T: PartialEq + Debug>(
    actual: &[T],
    expected: &[T],
    message: Option<String>,
) {
    if same(actual, expected) {
        fail(
            message,
            format!("the lists have the same items\n  list: {actual:?}\n  other: {expected:?}"),
        );
    }
}

/// What `assert_include_members!` runs.
#[doc(hidden)]
#[track_caller]
pub fn include_members<T: PartialEq + Debug>(actual: &[T], members: &[T], message: Option<String>) {
    let missing: Vec<&T> = members
        .iter()
        .filter(|member| !actual.contains(member))
        .collect();

    if !missing.is_empty() {
        fail(
            message,
            format!("the list does not have {missing:?}\n  list: {actual:?}"),
        );
    }
}

/// What `assert_not_include_members!` runs.
#[doc(hidden)]
#[track_caller]
pub fn not_include_members<T: PartialEq + Debug>(
    actual: &[T],
    members: &[T],
    message: Option<String>,
) {
    if members.iter().all(|member| actual.contains(member)) {
        fail(
            message,
            format!("the list has every item of {members:?}\n  list: {actual:?}"),
        );
    }
}

/// The same items, each one as many times, in any order.
fn same<T: PartialEq>(actual: &[T], expected: &[T]) -> bool {
    if actual.len() != expected.len() {
        return false;
    }

    let mut left: Vec<&T> = expected.iter().collect();

    actual
        .iter()
        .all(|item| match left.iter().position(|other| *other == item) {
            Some(index) => {
                left.swap_remove(index);
                true
            }
            None => false,
        })
}

/// Whether the value contains the subset, as chai-subset does.
fn contains(value: &Value, subset: &Value) -> bool {
    match (value, subset) {
        (Value::Object(value), Value::Object(subset)) => subset.iter().all(|(key, expected)| {
            value
                .get(key)
                .is_some_and(|actual| contains(actual, expected))
        }),
        (Value::Array(value), Value::Array(subset)) => subset
            .iter()
            .all(|expected| value.iter().any(|actual| contains(actual, expected))),
        (value, subset) => value == subset,
    }
}

#[track_caller]
fn json<T: Serialize + ?Sized>(value: &T) -> Value {
    match serde_json::to_value(value) {
        Ok(value) => value,
        Err(error) => panic!("the value cannot become JSON: {error}"),
    }
}

#[track_caller]
fn regex(pattern: &str) -> regex::Regex {
    match regex::Regex::new(pattern) {
        Ok(regex) => regex,
        Err(error) => panic!("`{pattern}` is not a valid regular expression: {error}"),
    }
}

#[track_caller]
fn fail(message: Option<String>, reason: String) {
    match message {
        Some(message) => panic!("{message}\n{reason}"),
        None => panic!("{reason}"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{contains, same};

    #[test]
    fn a_subset_follows_the_keys_and_the_items_in_any_order() {
        let value = json!({ "name": "Ana", "roles": ["admin", { "name": "staff", "level": 2 }] });

        assert!(contains(&value, &json!({ "name": "Ana" })));
        assert!(contains(
            &value,
            &json!({ "roles": [{ "name": "staff" }, "admin"] })
        ));
        assert!(!contains(&value, &json!({ "roles": ["owner"] })));
        assert!(!contains(&value, &json!({ "email": null })));
        assert!(contains(&json!(1), &json!(1)));
    }

    #[test]
    fn the_same_members_count_each_item() {
        assert!(same(&[1, 2, 2], &[2, 1, 2]));
        assert!(!same(&[1, 2, 2], &[1, 1, 2]));
        assert!(!same(&[1, 2], &[1, 2, 2]));
    }
}
