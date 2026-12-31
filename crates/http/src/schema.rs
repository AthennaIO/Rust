//! What a route expects of a request, and what it answers.

use std::future::Future;

use athenna_common::{Exception, Result, Value};
use athenna_validator::Validate;
use schemars::{JsonSchema, Schema, SchemaGenerator};

use crate::request::RequestParts;

/// The most problems of one 422, as the validator gives.
const MAX_ERRORS: usize = 100;

/// The parts of a request that a route expects: the parameters of the path, the query,
/// the body and the headers, and what the route answers.
///
/// Write it with `#[derive(RouteSchema)]` on a struct whose fields are `params`, `query`,
/// `body` and `headers`, each one a type with `#[derive(Validate)]`. A part without a field
/// stays JSON. `#[response(201, body = Order)]` says what the route answers with a status:
/// the OpenAPI document shows it, and `send()` keeps only the fields of `Order` in the body.
///
/// A method receives `ctx: Context<StoreOrder>` and reads `ctx.request.body()` as the type
/// of `body`. The parts are validated after the middlewares and before the method, and
/// every problem of every part comes in one 422. A route without a schema receives
/// `ctx: Context`, whose parts are JSON.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_validator::prelude::*;
/// use serde::Serialize;
///
/// #[derive(Debug, Validate)]
/// pub struct OrderParams {
///     pub id: u64,
/// }
///
/// #[derive(Debug, Validate)]
/// pub struct NewItem {
///     #[validate(min_length(2))]
///     pub name: String,
///     pub quantity: u32,
/// }
///
/// /// An order, as the API returns it.
/// #[derive(Serialize, Schema)]
/// pub struct Order {
///     pub id: u64,
///     pub items: u32,
/// }
///
/// #[derive(RouteSchema)]
/// #[response(201, body = Order)]
/// #[response(404)] // without a type: the body of an error
/// pub struct AddItem {
///     params: OrderParams,
///     body: NewItem,
/// }
///
/// async fn add_item(ctx: Context<AddItem>) -> Result<Response> {
///     let id = ctx.request.params().id;
///     let quantity = ctx.request.body().quantity;
///
///     ctx.response.status(201).send(Order { id, items: quantity })
/// }
///
/// Route::post("/orders/:id/items", add_item);
/// ```
pub trait RouteSchema: Sized + Send + Sync + 'static {
    /// The parameters of the path.
    type Params: Send + Sync + 'static;
    /// The query.
    type Query: Send + Sync + 'static;
    /// The body.
    type Body: Send + Sync + 'static;
    /// The headers.
    type Headers: Send + Sync + 'static;

    /// Read the parts of the request, before the method runs.
    #[doc(hidden)]
    fn read(request: &RequestParts) -> impl Future<Output = Result<Self>> + Send;

    /// The parameters of the path.
    #[doc(hidden)]
    fn params<'a>(&'a self, request: &'a RequestParts) -> &'a Self::Params;

    /// The query.
    #[doc(hidden)]
    fn query<'a>(&'a self, request: &'a RequestParts) -> &'a Self::Query;

    /// The body.
    #[doc(hidden)]
    fn body<'a>(&'a self, request: &'a RequestParts) -> &'a Self::Body;

    /// The headers.
    #[doc(hidden)]
    fn headers<'a>(&'a self, request: &'a RequestParts) -> &'a Self::Headers;

    /// The schemas of the parts that the route validates, for the OpenAPI document.
    #[doc(hidden)]
    fn describe(generator: &mut SchemaGenerator) -> Parts {
        let _ = generator;

        Parts::default()
    }

    /// What the route answers, from its `#[response(..)]`.
    #[doc(hidden)]
    fn answers() -> &'static [Answer] {
        &[]
    }
}

/// The schema of a route that has none: each part of the request is JSON.
///
/// `Context` is `Context<Untyped>`, so a project never writes it.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn store(ctx: Context<Untyped>) -> Result<Response> {
///     let name = ctx.request.body()["name"].as_str().unwrap_or("Ana");
///
///     ctx.response.status(201).send(json!({ "name": name }))
/// }
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct Untyped;

impl RouteSchema for Untyped {
    type Params = Value;
    type Query = Value;
    type Body = Value;
    type Headers = Value;

    async fn read(_: &RequestParts) -> Result<Self> {
        Ok(Self)
    }

    fn params<'a>(&'a self, request: &'a RequestParts) -> &'a Value {
        request.part(Part::Params)
    }

    fn query<'a>(&'a self, request: &'a RequestParts) -> &'a Value {
        request.part(Part::Query)
    }

    fn body<'a>(&'a self, request: &'a RequestParts) -> &'a Value {
        request.part(Part::Body)
    }

    fn headers<'a>(&'a self, request: &'a RequestParts) -> &'a Value {
        request.part(Part::Headers)
    }
}

/// The status of a `#[response(..)]`: a code, a range as `"2xx"`, or `default`.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    /// One status, as 201.
    Code(u16),
    /// Every status that starts with this digit, as 2 for `2XX`.
    Range(u16),
    /// Every other status.
    Default,
}

impl Status {
    /// The key of the answer in the OpenAPI document, as `201`, `2XX` or `default`.
    pub(crate) fn key(self) -> String {
        match self {
            Self::Code(code) => code.to_string(),
            Self::Range(digit) => format!("{digit}XX"),
            Self::Default => "default".to_string(),
        }
    }
}

/// One answer of a route, from `#[response(..)]`.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct Answer {
    /// The status of the answer.
    pub status: Status,
    /// The schema of its body. Without one, a status of error answers the body of an
    /// error, and another one answers no body.
    pub schema: Option<fn(&mut SchemaGenerator) -> Schema>,
    /// What the answer means, from `description = ".."`.
    pub description: Option<&'static str>,
}

/// The schema of a type, as a reference to it when it has a name.
#[doc(hidden)]
pub fn schema_of<T: JsonSchema>(generator: &mut SchemaGenerator) -> Schema {
    generator.subschema_for::<T>()
}

/// The schemas of the parts of a request that a route validates.
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct Parts {
    /// The parameters of the path, as an object.
    pub params: Option<Schema>,
    /// The query, as an object.
    pub query: Option<Schema>,
    /// The body.
    pub body: Option<Schema>,
    /// The headers, as an object.
    pub headers: Option<Schema>,
}

impl Parts {
    /// The schema of an object with the fields of a type.
    #[doc(hidden)]
    #[must_use]
    pub fn object_of<T: JsonSchema>(generator: &mut SchemaGenerator) -> Schema {
        T::json_schema(generator)
    }

    /// The route validates one of the parts, so it may answer 422.
    pub(crate) fn validates(&self) -> bool {
        self.params.is_some()
            || self.query.is_some()
            || self.body.is_some()
            || self.headers.is_some()
    }
}

/// A part of the request, with its name in the problems of a 422.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The parameters of the path.
    Params,
    /// The query.
    Query,
    /// The body.
    Body,
    /// The headers.
    Headers,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Self::Params => "params",
            Self::Query => "query",
            Self::Body => "body",
            Self::Headers => "headers",
        }
    }
}

impl RequestParts {
    /// One part of the request, as JSON: the validated one, once the `RouteSchema` of the
    /// route read it.
    #[doc(hidden)]
    #[must_use]
    pub fn part(&self, part: Part) -> &Value {
        self.validated
            .get()
            .and_then(|validated| validated.get(part))
            .unwrap_or_else(|| self.raw(part))
    }

    /// One part of the request, as it came.
    pub(crate) fn raw(&self, part: Part) -> &Value {
        match part {
            Part::Params => &self.params,
            Part::Query => &self.query,
            Part::Body => &self.body,
            Part::Headers => &self.headers,
        }
    }
}

/// The parts that a `RouteSchema` validated, as JSON.
#[derive(Default)]
pub(crate) struct Validated {
    params: Option<Value>,
    query: Option<Value>,
    body: Option<Value>,
    headers: Option<Value>,
}

impl Validated {
    fn get(&self, part: Part) -> Option<&Value> {
        match part {
            Part::Params => self.params.as_ref(),
            Part::Query => self.query.as_ref(),
            Part::Body => self.body.as_ref(),
            Part::Headers => self.headers.as_ref(),
        }
    }

    /// Keep the JSON of a part that was validated. The body keeps it as it is. The query
    /// keeps it as text, as `query()` reads it. The parameters and the headers keep their
    /// other keys too, as `host` or a parameter that the type does not have.
    fn set(&mut self, part: Part, written: Value, raw: &Value) {
        match part {
            Part::Body => self.body = Some(written),
            Part::Query => self.query = Some(textual(written)),
            Part::Params => self.params = Some(merged(raw, written)),
            Part::Headers => self.headers = Some(merged(raw, written)),
        }
    }
}

/// The numbers and the booleans of a part as text, as a URL or a header carries them.
fn textual(value: Value) -> Value {
    match value {
        Value::Number(number) => Value::String(number.to_string()),
        Value::Bool(flag) => Value::String(flag.to_string()),
        Value::Array(items) => Value::Array(items.into_iter().map(textual).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, textual(value)))
                .collect(),
        ),
        other => other,
    }
}

/// The keys of `raw`, with the ones that were validated in their place, as text.
fn merged(raw: &Value, written: Value) -> Value {
    let mut fields = raw.as_object().cloned().unwrap_or_default();

    if let Value::Object(written) = textual(written) {
        fields.extend(written);
    }

    Value::Object(fields)
}

/// Reads the parts of a request for `#[derive(RouteSchema)]`, and keeps the problems of
/// every part for one 422.
#[doc(hidden)]
pub struct Reader<'a> {
    request: &'a RequestParts,
    problems: Vec<Value>,
    failure: Option<Exception>,
    validated: Validated,
}

impl<'a> Reader<'a> {
    /// Start reading a request.
    #[must_use]
    #[doc(hidden)]
    pub fn new(request: &'a RequestParts) -> Self {
        Self {
            request,
            problems: Vec::new(),
            failure: None,
            validated: Validated::default(),
        }
    }

    /// Read one part, or keep its problems and give `None`.
    ///
    /// # Errors
    ///
    /// A failure that is not of validation, as a rule of the project that cannot run,
    /// comes as it is.
    #[doc(hidden)]
    pub async fn part<T: Validate>(&mut self, part: Part) -> Result<Option<T>> {
        let raw = self.request.raw(part);

        if part == Part::Body {
            // A slot of one request, written once. The fields are only read when a form
            // goes back to its page, whatever failed.
            let _ = self
                .request
                .write_only
                .set(crate::forms::write_only::<T> as fn() -> Vec<String>);
        }

        match T::validate(raw.clone()).await {
            Ok(value) => {
                self.validated.set(part, value.__to_value(raw), raw);

                Ok(Some(value))
            }
            Err(error) if error.code == "E_VALIDATION_ERROR" => {
                self.problems
                    .extend(error.details.iter().map(|problem| located(problem, part)));
                self.failure.get_or_insert(error);

                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Every part was read.
    ///
    /// # Errors
    ///
    /// A 422 with the problems of every part, when there is one.
    #[doc(hidden)]
    pub fn finish(self) -> Result<()> {
        match self.failure {
            None => {
                // A request is read once, so the slot is empty.
                let _ = self.request.validated.set(self.validated);

                Ok(())
            }
            Some(mut failure) => {
                let mut problems = self.problems;

                problems.truncate(MAX_ERRORS);
                failure.details = problems;

                Err(failure)
            }
        }
    }
}

/// A problem of a part, with the part after its field: `{ "field": "id", "in": "params" }`.
fn located(problem: &Value, part: Part) -> Value {
    let Value::Object(fields) = problem else {
        return problem.clone();
    };
    let mut located = serde_json::Map::new();

    for (key, value) in fields {
        located.insert(key.clone(), value.clone());

        if key == "field" {
            located.insert("in".to_string(), Value::from(part.name()));
        }
    }

    located
        .entry("in")
        .or_insert_with(|| Value::from(part.name()));

    Value::Object(located)
}

/// The failure of a part that `Reader` already reported.
#[doc(hidden)]
#[must_use]
pub fn unread() -> Exception {
    Exception::new("A part of the request was not read.")
}
