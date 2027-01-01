//! The filters of a list, read from the query: `page`, `limit`, `search`, `select`,
//! `includes`, `where` and `order_by`.

use std::future::{IntoFuture, Ready, ready};

use athenna_common::{Direction, FilterOptions, OrderBy, Result, Value, Where, WhereOperator};

use crate::exceptions::InvalidFilterException;

/// What to do when the client sends a filter that is not allowed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OnDenied {
    /// Fail with an [`InvalidFilterException`], a 422 that says the parameter and the value.
    #[default]
    Throw,
    /// Drop it, as if it was not sent.
    Ignore,
}

/// The filters of a list, from `ctx.request.filters()`. The methods say what the client
/// may send, and `.await` or `.sync()` reads them.
///
/// Without a method, nothing is restricted. `where` is a list of `field:op:value` with
/// commas between them, where `op` is one of `=`, `!=`, `>`, `>=`, `<`, `<=`, `in`,
/// `not_in`, `contains`, `not_contains`, `between` and `not_between`. A value is `null`, a
/// number, a boolean, JSON (`[...]` or `{...}`), a list as `a__b`, or a text, and quotes
/// keep a comma inside it. `order_by` is a list of fields, with `-` before a field for
/// `DESC`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// // GET /users?page=1&limit=20&search=ana&where=status:=:active&order_by=-created_at
/// async fn index(ctx: Context) -> Result<Response> {
///     let filters = ctx
///         .request
///         .filters()
///         .select(["id", "name", "status"])
///         .wheres(["status", "created_at"])
///         .order_by(["created_at", "name"])
///         .max_limit(50)
///         .await?;
///
///     ctx.response.send(json!({ "page": filters.page, "limit": filters.limit }))
/// }
/// ```
#[derive(Debug, Clone)]
#[must_use = "it reads nothing until `.await` or `.sync()`"]
pub struct RequestFiltersOptions {
    queries: Value,
    select: Option<Vec<String>>,
    includes: Option<Vec<String>>,
    wheres: Option<Vec<String>>,
    order_by: Option<Vec<String>>,
    search: bool,
    max_limit: Option<u64>,
    defaults: FilterOptions,
    on_denied: OnDenied,
}

impl RequestFiltersOptions {
    pub(crate) fn new(queries: Value) -> Self {
        Self {
            queries,
            select: None,
            includes: None,
            wheres: None,
            order_by: None,
            search: true,
            max_limit: None,
            defaults: FilterOptions::default(),
            on_denied: OnDenied::Throw,
        }
    }

    /// The columns that the client may ask in `select`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let filters = ctx.request.filters().select(["id", "name"]).await?;
    ///
    ///     ctx.response.send(json!({ "select": filters.select }))
    /// }
    /// ```
    pub fn select<T: Into<String>>(mut self, columns: impl IntoIterator<Item = T>) -> Self {
        self.select = Some(columns.into_iter().map(Into::into).collect());
        self
    }

    /// The relations that the client may load with `includes`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let filters = ctx.request.filters().includes(["profile"]).await?;
    ///
    ///     ctx.response.send(json!({ "includes": filters.includes }))
    /// }
    /// ```
    pub fn includes<T: Into<String>>(mut self, relations: impl IntoIterator<Item = T>) -> Self {
        self.includes = Some(relations.into_iter().map(Into::into).collect());
        self
    }

    /// The fields that the client may filter with `where`, written as the `field` of
    /// `field:op:value`, so `profile.bio` and `metadata->mode` are written so.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let filters = ctx.request.filters().wheres(["status", "profile.bio"]).await?;
    ///
    ///     ctx.response.send(json!({ "where": filters.wheres }))
    /// }
    /// ```
    pub fn wheres<T: Into<String>>(mut self, fields: impl IntoIterator<Item = T>) -> Self {
        self.wheres = Some(fields.into_iter().map(Into::into).collect());
        self
    }

    /// The fields that the client may sort with `order_by`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let filters = ctx.request.filters().order_by(["created_at"]).await?;
    ///
    ///     ctx.response.send(json!({ "order_by": filters.order_by }))
    /// }
    /// ```
    pub fn order_by<T: Into<String>>(mut self, fields: impl IntoIterator<Item = T>) -> Self {
        self.order_by = Some(fields.into_iter().map(Into::into).collect());
        self
    }

    /// Accept the `search` of the client, as it does unless `false`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let filters = ctx.request.filters().search(false).await?;
    ///
    ///     ctx.response.send(json!({ "search": filters.search })) // always ""
    /// }
    /// ```
    pub fn search(mut self, accept: bool) -> Self {
        self.search = accept;
        self
    }

    /// The largest `limit`: a larger one becomes it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let filters = ctx.request.filters().max_limit(50).await?;
    ///
    ///     ctx.response.send(json!({ "limit": filters.limit }))
    /// }
    /// ```
    pub fn max_limit(mut self, max: u64) -> Self {
        self.max_limit = Some(max);
        self
    }

    /// The values when the client does not send a parameter. Without it, the page is 0
    /// and the limit 10.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let filters = ctx
    ///         .request
    ///         .filters()
    ///         .defaults(FilterOptions {
    ///             limit: 25,
    ///             order_by: vec![OrderBy { field: "created_at".into(), direction: Direction::Desc }],
    ///             ..FilterOptions::default()
    ///         })
    ///         .await?;
    ///
    ///     ctx.response.send(json!({ "limit": filters.limit }))
    /// }
    /// ```
    pub fn defaults(mut self, defaults: FilterOptions) -> Self {
        self.defaults = defaults;
        self
    }

    /// What to do with a filter that is not allowed: fail, as it does unless
    /// [`OnDenied::Ignore`], or drop it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn index(ctx: Context) -> Result<Response> {
    ///     let filters = ctx
    ///         .request
    ///         .filters()
    ///         .select(["id"])
    ///         .on_denied(OnDenied::Ignore)
    ///         .await?;
    ///
    ///     ctx.response.send(json!({ "select": filters.select }))
    /// }
    /// ```
    pub fn on_denied(mut self, on_denied: OnDenied) -> Self {
        self.on_denied = on_denied;
        self
    }

    /// Read the filters now, without `.await`.
    ///
    /// # Errors
    ///
    /// An [`InvalidFilterException`], a 422, when the client sends a filter that is not
    /// allowed, unless [`OnDenied::Ignore`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// fn page(ctx: &Context) -> Result<u64> {
    ///     Ok(ctx.request.filters().sync()?.page)
    /// }
    /// ```
    pub fn sync(self) -> Result<FilterOptions> {
        let defaults = &self.defaults;
        let page = self.number("page").unwrap_or(as_number(defaults.page));
        let limit = self.number("limit").unwrap_or(as_number(defaults.limit));
        let search = if self.search {
            self.first("search")
                .unwrap_or_else(|| defaults.search.clone())
        } else {
            String::new()
        };

        Ok(FilterOptions {
            page: u64::try_from(page.max(0)).unwrap_or_default(),
            limit: self.clamp_limit(limit),
            search,
            select: self.list("select", self.select.as_deref(), &defaults.select)?,
            includes: self.list("includes", self.includes.as_deref(), &defaults.includes)?,
            wheres: self.parse_wheres()?,
            order_by: self.parse_order_by()?,
        })
    }

    /// The first value of a parameter, since a parameter sent twice is a list.
    fn first(&self, key: &str) -> Option<String> {
        let value = match self.queries.get(key)? {
            Value::Array(values) => values.first()?,
            value => value,
        };
        let text = match value {
            Value::Null => return None,
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };

        (!text.is_empty()).then_some(text)
    }

    /// A whole number of the query, as `2.7` gives 2.
    fn number(&self, key: &str) -> Option<i64> {
        let number = self.first(key)?.trim().parse::<f64>().ok()?;

        #[allow(
            clippy::cast_possible_truncation,
            reason = "a page or a limit far beyond `i64` becomes its largest value"
        )]
        number.is_finite().then(|| number.trunc() as i64)
    }

    fn clamp_limit(&self, limit: i64) -> u64 {
        let fallback = self.defaults.limit;
        let limit = if limit <= 0 {
            fallback
        } else {
            u64::try_from(limit).unwrap_or(fallback)
        };

        match self.max_limit {
            Some(max) if max > 0 && limit > max => max,
            _ => limit,
        }
    }

    fn list(
        &self,
        key: &str,
        allowed: Option<&[String]>,
        fallback: &[String],
    ) -> Result<Vec<String>> {
        let Some(raw) = self.first(key) else {
            return Ok(fallback.to_vec());
        };
        let mut values = Vec::new();

        for value in raw
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if self.allow(key, value, allowed)? {
                values.push(value.to_string());
            }
        }

        Ok(values)
    }

    fn parse_wheres(&self) -> Result<Vec<Where>> {
        let Some(raw) = self.first("where") else {
            return Ok(self.defaults.wheres.clone());
        };
        let mut wheres = Vec::new();

        for token in split_where_tokens(&raw) {
            let mut parts = token.split(':');
            let field = parts.next().unwrap_or_default();
            let op = parts.next().unwrap_or_default();
            let rest: Vec<&str> = parts.collect();
            let op = match op.parse::<WhereOperator>() {
                Ok(op) if !field.is_empty() => op,
                _ => {
                    self.deny("where", &token)?;
                    continue;
                }
            };

            if !self.allow("where", field, self.wheres.as_deref())? {
                continue;
            }

            wheres.push(Where::new(field, op, parse_value(&rest.join(":"))));
        }

        Ok(wheres)
    }

    fn parse_order_by(&self) -> Result<Vec<OrderBy>> {
        let Some(raw) = self.first("order_by") else {
            return Ok(self.defaults.order_by.clone());
        };
        let mut order_by = Vec::new();

        for value in raw
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let (field, direction) = match value.strip_prefix('-') {
                Some(field) => (field.trim(), Direction::Desc),
                None => (value, Direction::Asc),
            };

            if self.allow("order_by", field, self.order_by.as_deref())? {
                order_by.push(OrderBy {
                    field: field.to_string(),
                    direction,
                });
            }
        }

        Ok(order_by)
    }

    /// Tell if a value is in the allowed list, that allows all when there is none.
    fn allow(&self, parameter: &str, value: &str, allowed: Option<&[String]>) -> Result<bool> {
        match allowed {
            Some(allowed) if !allowed.iter().any(|each| each == value) => {
                self.deny(parameter, value)?;

                Ok(false)
            }
            _ => Ok(true),
        }
    }

    fn deny(&self, parameter: &str, value: &str) -> Result<()> {
        match self.on_denied {
            OnDenied::Ignore => Ok(()),
            OnDenied::Throw => Err(InvalidFilterException::new(parameter, value)),
        }
    }
}

impl IntoFuture for RequestFiltersOptions {
    type Output = Result<FilterOptions>;
    type IntoFuture = Ready<Result<FilterOptions>>;

    fn into_future(self) -> Self::IntoFuture {
        ready(self.sync())
    }
}

fn as_number(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Reads the filters of a list from a query, as `ctx.request.filters()` does.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// let filters = FiltersParser::parse(json!({ "page": "2", "order_by": "-created_at" })).sync()?;
///
/// assert_eq!(filters.page, 2);
/// assert_eq!(filters.order_by[0].direction, Direction::Desc);
/// # Ok::<(), Exception>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct FiltersParser;

impl FiltersParser {
    /// Read the filters of a query, as an object of JSON with a text or a list of texts in
    /// each parameter. The methods of [`RequestFiltersOptions`] say what is allowed.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let filters = FiltersParser::parse(json!({ "select": "id,password" }))
    ///     .select(["id", "name"])
    ///     .sync();
    ///
    /// assert_eq!(filters.unwrap_err().code, "E_INVALID_FILTER");
    /// ```
    pub fn parse(queries: Value) -> RequestFiltersOptions {
        RequestFiltersOptions::new(queries)
    }

    /// Split the text of `where` at its commas, except inside quotes and inside `[]` or
    /// `{}`, so `name:=:"a,b"` and `tags:in:["a","b"]` are one token each.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(
    ///     FiltersParser::split_where_tokens(r#"name:=:"a,b",age:>:18"#),
    ///     [r#"name:=:"a,b""#, "age:>:18"]
    /// );
    /// ```
    pub fn split_where_tokens(text: &str) -> Vec<String> {
        split_where_tokens(text)
    }

    /// The value of a token of `where`: `null`, JSON (`[...]` or `{...}`), a text in
    /// quotes, a number, a boolean, a list as `a__b`, or else the text itself.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(FiltersParser::parse_value("18"), json!(18));
    /// assert_eq!(FiltersParser::parse_value("a__b"), json!(["a", "b"]));
    /// assert_eq!(FiltersParser::parse_value("\"Lima, Ana\""), json!("Lima, Ana"));
    /// ```
    pub fn parse_value(raw: &str) -> Value {
        parse_value(raw)
    }
}

/// Split the text of `where` at its commas, except inside quotes and inside `[]` or `{}`.
fn split_where_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut depth = 0_usize;
    let mut escaped = false;
    let mut quote: Option<char> = None;

    for char in text.chars() {
        if escaped {
            token.push(char);
            escaped = false;
            continue;
        }

        if quote.is_some() && char == '\\' {
            token.push(char);
            escaped = true;
            continue;
        }

        if char == '"' || char == '\'' {
            if quote == Some(char) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(char);
            }

            token.push(char);
            continue;
        }

        if quote.is_none() {
            match char {
                '[' | '{' => depth += 1,
                ']' | '}' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    tokens.push(std::mem::take(&mut token));
                    continue;
                }
                _ => {}
            }
        }

        token.push(char);
    }

    tokens.push(token);
    tokens
        .into_iter()
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty())
        .collect()
}

/// The value of a token of `where`.
fn parse_value(raw: &str) -> Value {
    let value = decode(raw).unwrap_or_else(|| raw.to_string());

    if value == "null" {
        return Value::Null;
    }

    if (value.starts_with('[') && value.ends_with(']'))
        || (value.starts_with('{') && value.ends_with('}'))
    {
        return serde_json::from_str(&value).unwrap_or(Value::String(value));
    }

    if let Some(quote) = value
        .chars()
        .next()
        .filter(|char| *char == '"' || *char == '\'')
        && value.chars().count() >= 2
        && value.ends_with(quote)
    {
        return Value::String(value[1..value.len() - 1].to_string());
    }

    if is_number(&value) {
        // A whole number keeps every digit, as an id larger than 2^53.
        if let Ok(number) = value.parse::<i64>() {
            return Value::from(number);
        }

        if let Ok(number) = value.parse::<f64>() {
            return number_value(number);
        }
    }

    if value == "true" || value == "false" {
        return Value::Bool(value == "true");
    }

    if value.contains("__") {
        return Value::Array(value.split("__").map(Value::from).collect());
    }

    Value::String(value)
}

/// Decode the `%` of a text, or nothing when one of them is not valid.
fn decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'%' {
            let valid = bytes
                .get(index + 1..index + 3)
                .is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit));

            if !valid {
                return None;
            }

            index += 3;
        } else {
            index += 1;
        }
    }

    percent_encoding::percent_decode_str(raw)
        .decode_utf8()
        .ok()
        .map(|text| text.into_owned())
}

/// `-?\d+(\.\d+)?`.
fn is_number(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    let all_digits =
        |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());

    all_digits(whole) && fraction.is_none_or(all_digits)
}

/// A number of JSON: whole when it has no fraction, as `1.0` gives 1.
fn number_value(number: f64) -> Value {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "only a whole number inside the range of `i64` becomes an `i64`"
    )]
    if number.fract() == 0.0 && number.abs() < i64::MAX as f64 {
        return Value::from(number as i64);
    }

    serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number)
}

#[cfg(test)]
mod tests {
    use athenna_common::{Direction, FilterOptions, OrderBy, Where, WhereOperator};
    use serde_json::{Value, json};

    use super::{FiltersParser, OnDenied, RequestFiltersOptions};

    fn parse(queries: Value) -> RequestFiltersOptions {
        FiltersParser::parse(queries)
    }

    fn order(field: &str, direction: Direction) -> OrderBy {
        OrderBy {
            field: field.into(),
            direction,
        }
    }

    #[test]
    fn the_defaults_are_given_when_nothing_is_sent() {
        assert_eq!(parse(json!({})).sync().unwrap(), FilterOptions::default());
    }

    #[test]
    fn page_limit_and_search_are_read() {
        let filters = parse(json!({ "page": "2", "limit": "25", "search": "lima" }))
            .sync()
            .unwrap();

        assert_eq!((filters.page, filters.limit), (2, 25));
        assert_eq!(filters.search, "lima");
    }

    #[test]
    fn a_parameter_sent_twice_uses_its_first_value() {
        let filters = parse(json!({ "page": ["3", "4"], "search": ["a", "b"] }))
            .sync()
            .unwrap();

        assert_eq!(filters.page, 3);
        assert_eq!(filters.search, "a");
    }

    #[test]
    fn a_wrong_page_or_limit_is_fixed() {
        let page = |value: &str| parse(json!({ "page": value })).sync().unwrap().page;
        let limit = |value: &str| parse(json!({ "limit": value })).sync().unwrap().limit;

        assert_eq!(page("-2"), 0);
        assert_eq!(page("abc"), 0);
        assert_eq!(limit("0"), 10);
        assert_eq!(limit("abc"), 10);
        assert_eq!(limit("2.7"), 2);
    }

    #[test]
    fn the_limit_stops_at_max_limit() {
        let limit = |queries: Value| parse(queries).max_limit(50).sync().unwrap().limit;

        assert_eq!(limit(json!({ "limit": "500" })), 50);
        assert_eq!(limit(json!({ "limit": "20" })), 20);
        assert_eq!(parse(json!({})).max_limit(5).sync().unwrap().limit, 5);
    }

    #[test]
    fn the_defaults_are_used_only_when_the_parameter_is_not_sent() {
        let defaults = FilterOptions {
            limit: 20,
            order_by: vec![order("created_at", Direction::Desc)],
            ..FilterOptions::default()
        };
        let missing = parse(json!({})).defaults(defaults.clone()).sync().unwrap();
        let sent = parse(json!({ "limit": "5", "order_by": "name" }))
            .defaults(defaults)
            .sync()
            .unwrap();

        assert_eq!(missing.limit, 20);
        assert_eq!(missing.order_by, [order("created_at", Direction::Desc)]);
        assert_eq!(sent.limit, 5);
        assert_eq!(sent.order_by, [order("name", Direction::Asc)]);
    }

    #[test]
    fn select_and_includes_are_read() {
        let filters = parse(json!({ "select": "id, name,,email", "includes": "profile,products" }))
            .sync()
            .unwrap();

        assert_eq!(filters.select, ["id", "name", "email"]);
        assert_eq!(filters.includes, ["profile", "products"]);
    }

    #[test]
    fn order_by_has_a_direction() {
        let filters = parse(json!({ "order_by": "-created_at, name,metadata->title" }))
            .sync()
            .unwrap();

        assert_eq!(
            filters.order_by,
            [
                order("created_at", Direction::Desc),
                order("name", Direction::Asc),
                order("metadata->title", Direction::Asc),
            ]
        );
    }

    #[test]
    fn the_tokens_of_where_have_every_type_of_value() {
        let wheres = [
            "status:=:active",
            "age:>:18",
            "rate:<=:2.5",
            "negative:=:-3",
            "enabled:=:true",
            "deleted_at:=:null",
            "tags:in:a__b__c",
            "ids:in:[1,2]",
            "meta:=:{\"a\":1}",
            "name:contains:\"Lima, Ana\"",
            "time:=:10:30",
        ]
        .join(",");
        let filters = parse(json!({ "where": wheres })).sync().unwrap();

        assert_eq!(
            filters.wheres,
            [
                Where::new("status", WhereOperator::Equal, "active"),
                Where::new("age", WhereOperator::Greater, 18),
                Where::new("rate", WhereOperator::LessOrEqual, 2.5),
                Where::new("negative", WhereOperator::Equal, -3),
                Where::new("enabled", WhereOperator::Equal, true),
                Where::new("deleted_at", WhereOperator::Equal, Value::Null),
                Where::new("tags", WhereOperator::In, json!(["a", "b", "c"])),
                Where::new("ids", WhereOperator::In, json!([1, 2])),
                Where::new("meta", WhereOperator::Equal, json!({ "a": 1 })),
                Where::new("name", WhereOperator::Contains, "Lima, Ana"),
                Where::new("time", WhereOperator::Equal, "10:30"),
            ]
        );
    }

    #[test]
    fn the_tokens_of_where_keep_quotes_and_brackets() {
        assert_eq!(
            FiltersParser::split_where_tokens(r#"a:=:"x,y",b:in:[1,2],c:=:{"k":"v,w"},d:=:'q,r'"#),
            [
                r#"a:=:"x,y""#,
                "b:in:[1,2]",
                r#"c:=:{"k":"v,w"}"#,
                "d:=:'q,r'"
            ]
        );
        assert_eq!(
            FiltersParser::split_where_tokens("a:=:1, ,b:=:2,"),
            ["a:=:1", "b:=:2"]
        );
        assert!(FiltersParser::split_where_tokens("").is_empty());
        assert_eq!(
            FiltersParser::split_where_tokens(r"x:=:'it\'s, ok'"),
            [r"x:=:'it\'s, ok'"]
        );
    }

    #[test]
    fn a_broken_json_stays_a_text() {
        assert_eq!(FiltersParser::parse_value("[1,2"), json!("[1,2"));
        assert_eq!(FiltersParser::parse_value("{a:1}"), json!("{a:1}"));
    }

    #[test]
    fn the_escapes_are_decoded_and_a_wrong_one_is_kept() {
        assert_eq!(FiltersParser::parse_value("a%20b"), json!("a b"));
        assert_eq!(FiltersParser::parse_value("100%"), json!("100%"));
        assert_eq!(FiltersParser::parse_value("%41%zz"), json!("%41%zz"));
    }

    #[test]
    fn a_number_keeps_its_digits() {
        assert_eq!(
            FiltersParser::parse_value("9007199254740993"),
            json!(9_007_199_254_740_993_i64)
        );
        assert_eq!(FiltersParser::parse_value("007"), json!(7));
        assert_eq!(FiltersParser::parse_value("1.0"), json!(1));
        assert_eq!(FiltersParser::parse_value("1e3"), json!("1e3"));
        assert_eq!(FiltersParser::parse_value("'x'"), json!("x"));
    }

    #[test]
    fn a_field_of_a_relation_or_of_json_is_read() {
        let filters = parse(json!({ "where": "avatar.name:=:x,metadata->mode:=:y" }))
            .sync()
            .unwrap();

        assert_eq!(
            filters.wheres,
            [
                Where::new("avatar.name", WhereOperator::Equal, "x"),
                Where::new("metadata->mode", WhereOperator::Equal, "y"),
            ]
        );
    }

    #[test]
    fn what_is_not_in_the_list_fails() {
        let fails = |filters: RequestFiltersOptions| filters.sync().unwrap_err().code.clone();

        assert_eq!(
            fails(parse(json!({ "where": "password:=:x" })).wheres(["name"])),
            "E_INVALID_FILTER"
        );
        assert_eq!(
            fails(parse(json!({ "order_by": "-password" })).order_by(["name"])),
            "E_INVALID_FILTER"
        );
        assert_eq!(
            fails(parse(json!({ "select": "password" })).select(["name"])),
            "E_INVALID_FILTER"
        );
        assert_eq!(
            fails(parse(json!({ "includes": "secrets" })).includes(["profile"])),
            "E_INVALID_FILTER"
        );
    }

    #[test]
    fn the_error_says_the_parameter_and_the_value() {
        let error = parse(json!({ "where": "password:=:x" }))
            .wheres(["name"])
            .sync()
            .unwrap_err();

        assert_eq!(error.status, 422);
        assert_eq!(error.code, "E_INVALID_FILTER");
        assert_eq!(error.name, "InvalidFilterException");
        assert_eq!(
            error.message,
            "The value \"password\" is not allowed in the \"where\" query parameter."
        );
    }

    #[test]
    fn what_is_not_in_the_list_is_dropped_with_ignore() {
        let filters = parse(json!({
            "where": "password:=:x,name:=:y",
            "order_by": "-password,name",
            "select": "password,name",
            "includes": "secrets,profile",
        }))
        .wheres(["name"])
        .order_by(["name"])
        .select(["name"])
        .includes(["profile"])
        .on_denied(OnDenied::Ignore)
        .sync()
        .unwrap();

        assert_eq!(
            filters.wheres,
            [Where::new("name", WhereOperator::Equal, "y")]
        );
        assert_eq!(filters.order_by, [order("name", Direction::Asc)]);
        assert_eq!(filters.select, ["name"]);
        assert_eq!(filters.includes, ["profile"]);
    }

    #[test]
    fn without_a_list_everything_is_allowed() {
        let filters = parse(json!({ "where": "password:=:x", "order_by": "-password" }))
            .select(["name"])
            .sync()
            .unwrap();

        assert_eq!(
            filters.wheres,
            [Where::new("password", WhereOperator::Equal, "x")]
        );
        assert_eq!(filters.order_by, [order("password", Direction::Desc)]);
    }

    #[test]
    fn a_broken_token_of_where_is_denied() {
        assert!(parse(json!({ "where": "name:like:x" })).sync().is_err());
        assert!(parse(json!({ "where": "name" })).sync().is_err());
        assert!(parse(json!({ "where": ":=:x" })).sync().is_err());
        assert_eq!(
            parse(json!({ "where": "name:like:x,age:>:1" }))
                .on_denied(OnDenied::Ignore)
                .sync()
                .unwrap()
                .wheres,
            [Where::new("age", WhereOperator::Greater, 1)]
        );
    }

    #[test]
    fn search_is_dropped_when_it_is_off() {
        let filters = parse(json!({ "search": "lima" }))
            .search(false)
            .sync()
            .unwrap();

        assert_eq!(filters.search, "");
    }
}
