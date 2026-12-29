use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::compare;
use crate::{Enum, PaginationOptions};

/// How a [`Where`] compares the field with its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Enum)]
pub enum WhereOperator {
    /// `=`: the same value.
    #[value("=")]
    Equal,
    /// `!=`: another value.
    #[value("!=")]
    NotEqual,
    /// `>`: larger.
    #[value(">")]
    Greater,
    /// `>=`: larger or the same.
    #[value(">=")]
    GreaterOrEqual,
    /// `<`: smaller.
    #[value("<")]
    Less,
    /// `<=`: smaller or the same.
    #[value("<=")]
    LessOrEqual,
    /// `in`: one of the values of a list.
    #[value("in")]
    In,
    /// `not_in`: none of the values of a list.
    #[value("not_in")]
    NotIn,
    /// `contains`: a text that has another, in any case, or a list that has the value.
    #[value("contains")]
    Contains,
    /// `not_contains`: the opposite of `contains`.
    #[value("not_contains")]
    NotContains,
    /// `between`: between the two values of a list, both included.
    #[value("between")]
    Between,
    /// `not_between`: outside of the two values of a list.
    #[value("not_between")]
    NotBetween,
}

/// The order of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Enum)]
pub enum Direction {
    /// From the smallest to the largest. It is `ASC` in JSON.
    #[default]
    #[value("ASC")]
    Asc,
    /// From the largest to the smallest. It is `DESC` in JSON.
    #[value("DESC")]
    Desc,
}

/// A condition on a field, such as `age >= 18`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Where {
    /// The name of the field.
    pub field: String,
    /// How the field is compared.
    pub op: WhereOperator,
    /// The value to compare with.
    pub value: Value,
}

impl Where {
    /// Create a condition.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let adult = Where::new("age", WhereOperator::GreaterOrEqual, 18);
    ///
    /// assert!(Filters::matches(&json!({ "age": 20 }), &[adult]));
    /// ```
    pub fn new(field: impl Into<String>, op: WhereOperator, value: impl Into<Value>) -> Self {
        Self {
            field: field.into(),
            op,
            value: value.into(),
        }
    }
}

/// The field and the direction to sort a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderBy {
    /// The name of the field.
    pub field: String,
    /// `ASC` or `DESC`.
    pub direction: Direction,
}

/// What a request asks of a list: the page, the search, the fields and the conditions.
///
/// In JSON, the keys are in `camelCase` and the conditions are in `where`, which is a
/// reserved word in Rust.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let filters: FilterOptions = serde_json::from_value(json!({
///     "page": 2,
///     "where": [{ "field": "status", "op": "=", "value": "active" }],
///     "orderBy": [{ "field": "createdAt", "direction": "DESC" }]
/// }))
/// .unwrap();
///
/// assert_eq!(filters.limit, 10);
/// assert_eq!(filters.wheres[0].op, WhereOperator::Equal);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FilterOptions {
    /// The page, starting at 0.
    pub page: u64,
    /// How many items each page has. It is 10 when not informed.
    pub limit: u64,
    /// A text to search for.
    pub search: String,
    /// The fields to return. Empty means all of them.
    pub select: Vec<String>,
    /// The relations to load.
    pub includes: Vec<String>,
    /// The conditions that each item must meet. In JSON, it is `where`.
    #[serde(rename = "where")]
    pub wheres: Vec<Where>,
    /// How to sort the list.
    pub order_by: Vec<OrderBy>,
}

impl Default for FilterOptions {
    fn default() -> Self {
        Self {
            page: 0,
            limit: 10,
            search: String::new(),
            select: Vec::new(),
            includes: Vec::new(),
            wheres: Vec::new(),
            order_by: Vec::new(),
        }
    }
}

impl FilterOptions {
    /// The page and the limit, ready for a pagination.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let filters = FilterOptions { page: 3, ..FilterOptions::default() };
    ///
    /// assert_eq!(filters.pagination().page, 3);
    /// ```
    pub fn pagination(&self) -> PaginationOptions {
        PaginationOptions {
            page: self.page,
            limit: self.limit,
            ..PaginationOptions::default()
        }
    }
}

/// Check if a value meets the conditions of a [`FilterOptions`], without a database.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let user = json!({ "status": "active", "age": 20 });
/// let wheres = [
///     Where::new("status", WhereOperator::Equal, "active"),
///     Where::new("age", WhereOperator::Between, json!([18, 30])),
/// ];
///
/// assert!(Filters::matches(&user, &wheres));
/// ```
pub struct Filters;

impl Filters {
    /// Every operator, in the order of [`WhereOperator`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Filters::operators().len(), 12);
    /// ```
    pub fn operators() -> &'static [WhereOperator] {
        WhereOperator::values()
    }

    /// Check if a text is an operator, such as `not_in`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Filters::is_operator("not_in"));
    /// assert!(!Filters::is_operator("like"));
    /// ```
    pub fn is_operator(text: &str) -> bool {
        text.parse::<WhereOperator>().is_ok()
    }

    /// Check if an object meets all the conditions.
    ///
    /// A condition on a field that the object does not have is ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let user = json!({ "name": "Ana" });
    ///
    /// assert!(Filters::matches(&user, &[Where::new("age", WhereOperator::Equal, 22)]));
    /// assert!(!Filters::matches(&user, &[Where::new("name", WhereOperator::Equal, "Bia")]));
    /// ```
    pub fn matches(object: &Value, wheres: &[Where]) -> bool {
        wheres
            .iter()
            .all(|condition| match object.get(&condition.field) {
                Some(value) => Self::compare(value, condition.op, &condition.value),
                None => true,
            })
    }

    /// Compare a value with another.
    ///
    /// `>`, `>=`, `<` and `<=` work with two numbers or two texts. For other values they
    /// are `false`, where JavaScript would convert one of them.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert!(Filters::compare(&json!(20), WhereOperator::Greater, &json!(19.5)));
    /// assert!(Filters::compare(&json!("Ana Lima"), WhereOperator::Contains, &json!("lima")));
    /// ```
    pub fn compare(value: &Value, op: WhereOperator, target: &Value) -> bool {
        let order = || compare::order(value, target);
        let in_list = || {
            target
                .as_array()
                .map(|list| list.iter().any(|item| compare::same(value, item)))
        };

        match op {
            WhereOperator::Equal => compare::same(value, target),
            WhereOperator::NotEqual => !compare::same(value, target),
            WhereOperator::Greater => order() == Some(Ordering::Greater),
            WhereOperator::GreaterOrEqual => order().is_some_and(Ordering::is_ge),
            WhereOperator::Less => order() == Some(Ordering::Less),
            WhereOperator::LessOrEqual => order().is_some_and(Ordering::is_le),
            WhereOperator::In => in_list() == Some(true),
            WhereOperator::NotIn => in_list() == Some(false),
            WhereOperator::Contains => contains(value, target),
            WhereOperator::NotContains => !contains(value, target),
            WhereOperator::Between => between(value, target) == Some(true),
            WhereOperator::NotBetween => between(value, target) == Some(false),
        }
    }
}

fn contains(value: &Value, target: &Value) -> bool {
    match (value, target) {
        (Value::String(text), Value::String(part)) => {
            text.to_lowercase().contains(&part.to_lowercase())
        }
        (Value::Array(list), _) => list.iter().any(|item| compare::same(item, target)),
        _ => false,
    }
}

/// `None` when the target is not a list with two values.
fn between(value: &Value, target: &Value) -> Option<bool> {
    let [min, max] = target.as_array()?.as_slice() else {
        return None;
    };

    let above_min = compare::order(value, min).is_some_and(Ordering::is_ge);
    let below_max = compare::order(value, max).is_some_and(Ordering::is_le);

    Some(above_min && below_max)
}
