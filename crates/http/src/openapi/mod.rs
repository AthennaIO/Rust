//! The OpenAPI document of the routes.

pub(crate) mod config;

use std::any::TypeId;
use std::collections::{HashMap, HashSet};
#[cfg(feature = "swagger")]
use std::sync::{Arc, Mutex, PoisonError};

use athenna_common::{Value, json};
use athenna_config::{App, Config};
use http::{Method, StatusCode};
use linkme::distributed_slice;
use schemars::generate::SchemaSettings;
use schemars::{Schema, SchemaGenerator};
use serde_json::Map;

use crate::router::{self, Documented};
use crate::schema::{Answer, Parts, Status};
use config::OpenApiConfig;

/// The `///` of a method of a controller, that `#[controller]` on its `impl` keeps.
#[doc(hidden)]
pub struct MethodDoc {
    /// The type of the method, as `OrderController::show` has it in `Route::get()`.
    pub id: fn() -> TypeId,
    /// The first paragraph.
    pub summary: &'static str,
    /// The rest.
    pub description: &'static str,
}

/// The `///` of the methods of every controller, from every crate that is linked.
#[doc(hidden)]
#[distributed_slice]
pub static METHOD_DOCS: [MethodDoc];

/// The type of a value, as the one of a method.
#[doc(hidden)]
pub fn type_id_of<T: 'static>(_: &T) -> TypeId {
    TypeId::of::<T>()
}

/// The last document, with the versions of the routes and of the configuration it came
/// from.
#[cfg(feature = "swagger")]
static CACHE: Mutex<Option<(u64, u64, Arc<Value>)>> = Mutex::new(None);

/// The document, built again only when the routes or the configuration changed.
#[cfg(feature = "swagger")]
pub(crate) fn cached() -> Arc<Value> {
    let (version, routes) = router::documented();
    let settings = athenna_config::__private::version();
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);

    if let Some((built, read, document)) = &*cache
        && *built == version
        && *read == settings
    {
        return Arc::clone(document);
    }

    let document = Arc::new(build(routes));

    *cache = Some((
        version,
        athenna_config::__private::version(),
        Arc::clone(&document),
    ));

    document
}

/// The document of the current routes.
pub(crate) fn document() -> Value {
    build(router::documented().1)
}

fn build(routes: Vec<Documented>) -> Value {
    let config = Config::get::<OpenApiConfig>();
    let app = Config::get::<App>();
    let docs: HashMap<TypeId, &MethodDoc> =
        METHOD_DOCS.iter().map(|doc| ((doc.id)(), doc)).collect();
    let mut generator = SchemaGenerator::new(SchemaSettings::draft2020_12().with(|settings| {
        settings.definitions_path = "/components/schemas".into();
        settings.meta_schema = None;
    }));
    let security_headers: HashSet<String> = config
        .security_schemes
        .values()
        .filter_map(config::SecurityScheme::header)
        .collect();
    let mut paths = Map::new();
    let mut ids = HashSet::new();
    let mut errors = Errors::default();

    for route in routes {
        let parts = (route.handler.described.parts)(&mut generator);
        let answers = (route.handler.described.answers)();
        let doc = docs.get(&route.handler.id);
        let methods: Vec<&Method> = route
            .methods
            .iter()
            .filter(|method| **method != Method::HEAD || !route.methods.contains(&Method::GET))
            .collect();
        let mut parameters = parameters(&route.url, &parts, &security_headers);

        // An object of the query is sent as `filter[status]=paid`.
        for parameter in &mut parameters {
            if parameter["in"] == "query" && is_object(&parameter["schema"], &generator, 0) {
                parameter["style"] = json!("deepObject");
                parameter["explode"] = json!(true);
            }
        }

        let responses = responses(answers, &parts, &mut generator, &mut errors);
        let path = paths
            .entry(path_of(&route.url))
            .or_insert_with(|| Value::Object(Map::new()));

        for method in &methods {
            let mut operation = Map::new();
            let summary = route
                .doc
                .summary
                .clone()
                .or_else(|| doc.map(|doc| doc.summary.to_string()));
            let description = route
                .doc
                .description
                .clone()
                .or_else(|| doc.map(|doc| doc.description.to_string()));

            if !route.doc.tags.is_empty() {
                operation.insert("tags".into(), json!(route.doc.tags));
            }

            if let Some(summary) = summary.filter(|text| !text.is_empty()) {
                operation.insert("summary".into(), json!(summary));
            }

            if let Some(description) = description.filter(|text| !text.is_empty()) {
                operation.insert("description".into(), json!(description));
            }

            if let Some(name) = &route.name {
                let id = match methods.len() {
                    1 => name.clone(),
                    _ => format!("{name}.{}", method.as_str().to_lowercase()),
                };

                if ids.insert(id.clone()) {
                    operation.insert("operationId".into(), json!(id));
                }
            }

            if !parameters.is_empty() {
                operation.insert("parameters".into(), json!(parameters));
            }

            if let Some(body) = &parts.body {
                let content_type = match has_file(body.as_value(), &generator, 0) {
                    true => "multipart/form-data",
                    false => "application/json",
                };

                operation.insert(
                    "requestBody".into(),
                    json!({ "required": true, "content": { content_type: { "schema": body } } }),
                );
            }

            operation.insert("responses".into(), Value::Object(responses.clone()));

            if route.doc.deprecated {
                operation.insert("deprecated".into(), json!(true));
            }

            if !route.doc.security.is_empty() {
                operation.insert("security".into(), requirements(&route.doc.security));
            }

            if let Value::Object(path) = path {
                path.insert(method.as_str().to_lowercase(), Value::Object(operation));
            }
        }
    }

    let mut schemas = generator.take_definitions(true);

    errors.add(&mut schemas);

    let mut info = Map::new();

    info.insert(
        "title".into(),
        json!(config.title.clone().unwrap_or_else(|| app.name.clone())),
    );
    info.insert(
        "version".into(),
        json!(
            config
                .version
                .clone()
                .unwrap_or_else(|| app.version.clone())
        ),
    );

    if let Some(description) = config
        .description
        .clone()
        .or_else(|| Some(app.description.clone()))
        .filter(|text| !text.is_empty())
    {
        info.insert("description".into(), json!(description));
    }

    let mut document = Map::new();

    document.insert("openapi".into(), json!("3.1.0"));
    document.insert("info".into(), Value::Object(info));

    if !config.servers.is_empty() {
        let servers: Vec<Value> = config
            .servers
            .iter()
            .map(|url| json!({ "url": url }))
            .collect();

        document.insert("servers".into(), json!(servers));
    }

    if !config.tags.is_empty() {
        document.insert("tags".into(), json!(config.tags));
    }

    if !config.security.is_empty() {
        document.insert("security".into(), requirements(&config.security));
    }

    if let Some(external) = &config.external_docs {
        document.insert("externalDocs".into(), json!(external));
    }

    document.insert("paths".into(), Value::Object(paths));

    let mut components = Map::new();

    if !schemas.is_empty() {
        components.insert("schemas".into(), Value::Object(schemas));
    }

    if !config.security_schemes.is_empty() {
        components.insert("securitySchemes".into(), json!(config.security_schemes));
    }

    if !components.is_empty() {
        document.insert("components".into(), Value::Object(components));
    }

    Value::Object(document)
}

/// `/orders/:id` as OpenAPI writes it: `/orders/{id}`.
fn path_of(url: &str) -> String {
    url.split('/')
        .map(|part| match part.strip_prefix(':') {
            Some(name) => format!("{{{name}}}"),
            None => part.to_string(),
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The parameters of the path, the query and the headers.
fn parameters(url: &str, parts: &Parts, security_headers: &HashSet<String>) -> Vec<Value> {
    let mut parameters = Vec::new();
    let names: Vec<&str> = url
        .split('/')
        .filter_map(|part| part.strip_prefix(':'))
        .collect();
    let mut in_path = properties(parts.params.as_ref(), "path", true);

    for name in names {
        match in_path
            .iter()
            .position(|parameter| parameter["name"] == name)
        {
            Some(position) => parameters.push(in_path.remove(position)),
            None => parameters.push(json!({
                "name": name,
                "in": "path",
                "required": true,
                "schema": { "type": "string" },
            })),
        }
    }

    parameters.extend(properties(parts.query.as_ref(), "query", false));
    parameters.extend(
        properties(parts.headers.as_ref(), "header", false)
            .into_iter()
            .filter(|parameter| {
                parameter["name"]
                    .as_str()
                    .is_none_or(|name| !security_headers.contains(&name.to_lowercase()))
            }),
    );

    parameters
}

/// Each field of an object as a parameter.
fn properties(schema: Option<&Schema>, place: &str, always: bool) -> Vec<Value> {
    let Some(schema) = schema.map(Schema::as_value) else {
        return Vec::new();
    };
    let required: Vec<&str> = schema["required"]
        .as_array()
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let Some(fields) = schema["properties"].as_object() else {
        return Vec::new();
    };

    fields
        .iter()
        .map(|(name, field)| {
            let mut field = field.clone();
            let description = field
                .as_object_mut()
                .and_then(|field| field.remove("description"));
            let mut parameter = json!({
                "name": name,
                "in": place,
                "required": always || required.contains(&name.as_str()),
                "schema": field,
            });

            if let Some(description) = description {
                parameter["description"] = description;
            }

            parameter
        })
        .collect()
}

/// The answers of a route, with a 422 when it validates a part.
fn responses(
    answers: &[Answer],
    parts: &Parts,
    generator: &mut SchemaGenerator,
    errors: &mut Errors,
) -> Map<String, Value> {
    let mut responses = Map::new();

    if answers.is_empty() {
        responses.insert("200".into(), json!({ "description": "Default Response" }));
    }

    for answer in answers {
        let schema = answer.schema.map(|schema| schema(generator));
        let description = answer
            .description
            .map(str::to_string)
            .or_else(|| {
                schema
                    .as_ref()
                    .and_then(|schema| described(schema, generator))
            })
            .unwrap_or_else(|| reason(answer.status));
        let mut response = json!({ "description": description });

        match schema {
            Some(schema) => {
                response["content"] = json!({ "application/json": { "schema": schema } });
            }
            None if failure(answer.status) => {
                response["content"] =
                    json!({ "application/json": { "schema": errors.exception() } });
            }
            None => {}
        }

        responses.insert(answer.status.key(), response);
    }

    if parts.validates() && !responses.contains_key("422") {
        responses.insert(
            "422".into(),
            json!({
                "description": "Validation failure",
                "content": { "application/json": { "schema": errors.validation() } },
            }),
        );
    }

    responses
}

/// Tell if a body has a file, as a field of `UploadedFile`: it is sent as a form,
/// `multipart/form-data`.
fn has_file(schema: &Value, generator: &SchemaGenerator, depth: usize) -> bool {
    // A type that has itself has no end.
    if depth > 8 {
        return false;
    }

    let schema = schema["$ref"]
        .as_str()
        .and_then(|reference| reference.strip_prefix("#/components/schemas/"))
        .and_then(|name| generator.definitions().get(name))
        .unwrap_or(schema);
    let inside = |value: &Value| has_file(value, generator, depth + 1);

    schema["format"] == "binary"
        || schema["properties"]
            .as_object()
            .is_some_and(|properties| properties.values().any(inside))
        || inside(&schema["items"])
        || ["anyOf", "oneOf", "allOf"]
            .iter()
            .filter_map(|key| schema[key].as_array())
            .any(|all| all.iter().any(inside))
}

/// Tell if a schema is an object, as a struct of the query, also behind a `$ref` or an
/// `Option`.
fn is_object(schema: &Value, generator: &SchemaGenerator, depth: usize) -> bool {
    if depth > 8 {
        return false;
    }

    let schema = schema["$ref"]
        .as_str()
        .and_then(|reference| reference.strip_prefix("#/components/schemas/"))
        .and_then(|name| generator.definitions().get(name))
        .unwrap_or(schema);

    schema["type"] == "object"
        || schema["properties"].is_object()
        || ["anyOf", "oneOf"]
            .iter()
            .filter_map(|key| schema[key].as_array())
            .any(|all| all.iter().any(|each| is_object(each, generator, depth + 1)))
}

/// The `///` of a type with a name, or of the schema itself.
fn described(schema: &Schema, generator: &SchemaGenerator) -> Option<String> {
    let value = schema.as_value();
    let named = value["$ref"]
        .as_str()
        .and_then(|reference| reference.strip_prefix("#/components/schemas/"))
        .and_then(|name| generator.definitions().get(name));

    named
        .unwrap_or(value)
        .get("description")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The text of a status, as `Created`.
fn reason(status: Status) -> String {
    match status {
        Status::Code(code) => StatusCode::from_u16(code)
            .ok()
            .and_then(|status| status.canonical_reason())
            .unwrap_or("Default Response")
            .to_string(),
        Status::Range(_) | Status::Default => "Default Response".to_string(),
    }
}

/// A status of an error answers the body of an error without a type.
fn failure(status: Status) -> bool {
    match status {
        Status::Code(code) => code >= 400,
        Status::Range(digit) => digit >= 4,
        Status::Default => true,
    }
}

/// `[{ "bearer": [] }]`: any of the schemes is enough.
fn requirements(names: &[String]) -> Value {
    Value::Array(names.iter().map(|name| json!({ name: [] })).collect())
}

/// The schemas of the bodies of errors that the document uses.
#[derive(Default)]
struct Errors {
    exception: bool,
    validation: bool,
}

impl Errors {
    const EXCEPTION: &'static str = "Exception";
    const VALIDATION: &'static str = "ValidationError";

    fn exception(&mut self) -> Value {
        self.exception = true;

        json!({ "$ref": format!("#/components/schemas/{}", Self::EXCEPTION) })
    }

    fn validation(&mut self) -> Value {
        self.validation = true;

        json!({ "$ref": format!("#/components/schemas/{}", Self::VALIDATION) })
    }

    /// Add the schemas used, unless the project has its own with the same name.
    fn add(&self, schemas: &mut Map<String, Value>) {
        let error = |details: Value| {
            json!({
                "type": "object",
                "properties": {
                    "status": { "type": "integer" },
                    "code": { "type": "string" },
                    "name": { "type": "string" },
                    "message": { "type": "string" },
                    "help": { "type": "string" },
                    "details": details,
                },
                "required": ["status", "code", "name", "message"],
            })
        };

        if self.exception {
            schemas
                .entry(Self::EXCEPTION)
                .or_insert_with(|| error(json!({ "type": "array" })));
        }

        if self.validation {
            schemas.entry(Self::VALIDATION).or_insert_with(|| {
                error(json!({
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "message": { "type": "string" },
                            "rule": { "type": "string" },
                            "field": { "type": "string" },
                            "in": { "enum": ["params", "query", "body", "headers"] },
                            "index": { "type": "integer" },
                            "meta": {},
                        },
                        "required": ["message", "rule", "field"],
                    },
                }))
            });
        }
    }
}
