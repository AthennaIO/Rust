//! The OpenAPI document of the routes.
#![allow(clippy::unwrap_used, dead_code)]

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_validator::prelude::*;
use serde::Serialize;

#[derive(Debug, Validate)]
struct OrderParams {
    /// The id of the order.
    id: u64,
}

#[derive(Debug, Validate)]
struct OrderQuery {
    page: Option<u32>,
}

#[derive(Debug, Validate)]
struct Signed {
    #[serde(rename = "x-signature")]
    signature: String,
    #[serde(rename = "x-api-key")]
    key: String,
}

/// A new order.
#[derive(Debug, Validate)]
struct NewOrder {
    #[validate(min_length(2))]
    name: String,
}

/// An order, as the API returns it.
#[derive(Serialize, Schema)]
struct Order {
    id: u64,
    name: String,
}

#[derive(RouteSchema)]
#[response(201, body = Order)]
#[response(404)]
#[response(204, description = "Nothing changed.")]
struct StoreOrder {
    params: OrderParams,
    query: OrderQuery,
    body: NewOrder,
    headers: Signed,
}

#[derive(RouteSchema)]
#[response(200, body = Vec<Order>)]
struct ListOrders;

#[controller]
struct OrderController;

#[controller]
impl OrderController {
    /// List the orders
    /// of the shop.
    ///
    /// The newest come first.
    ///
    /// They are `paginated`.
    pub async fn index(&self, ctx: Context<ListOrders>) -> Result<Response> {
        ctx.response.send(json!([]))
    }

    /// Create an order.
    pub async fn store(&self, ctx: Context<StoreOrder>) -> Result<Response> {
        ctx.response
            .status(201)
            .send(json!({ "id": 1, "name": ctx.request.body().name }))
    }

    pub async fn show(&self, ctx: Context) -> Result<Response> {
        ctx.response.send(json!({}))
    }

    /// Generic, so it has no summary.
    pub async fn generic<T: Default + Send>(&self, ctx: Context) -> Result<Response> {
        let _ = T::default();

        ctx.response.send(())
    }

    /// Never compiled, so its `///` is not either.
    #[cfg(any())]
    pub async fn never(&self, ctx: Context) -> Result<Response> {
        ctx.response.send(())
    }

    /// With an `impl Trait`, so it has no summary.
    pub fn helper(&self, value: impl Into<String>) -> String {
        value.into()
    }
}

#[tokio::test]
async fn describes_each_route() {
    Config::set(
        "openapi.security_schemes",
        OpenApiConfig::security_schemes([
            ("bearer", SecurityScheme::bearer()),
            ("apiKey", SecurityScheme::api_key("X-Api-Key")),
        ]),
    )
    .unwrap();
    Config::set("openapi.title", "Shop").unwrap();

    Route::group(|| {
        Route::get("/orders", OrderController::index)
            .name("orders.index")
            .tags(["list"]);
        Route::post("/orders/:id/items", OrderController::store).name("orders.store");
        Route::get("/orders/:id", OrderController::show).deprecated();
    })
    .tags(["orders"])
    .security("bearer");
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"))
        .summary("Tell if the server is up")
        .description("Answers `ok`.");
    Route::post("/webhooks", async |ctx: Context| ctx.response.send(())).hide();
    Route::route(
        "/search",
        [Method::GET, Method::POST],
        async |ctx: Context| ctx.response.send(json!([])),
    )
    .name("search");
    Route::get("/files/*", async |ctx: Context| ctx.response.send(()));

    let document = Server::get_swagger();
    let paths = &document["paths"];
    let index = &paths["/orders"]["get"];
    let store = &paths["/orders/{id}/items"]["post"];

    assert_eq!(document["openapi"], "3.1.0");
    assert_eq!(document["info"]["title"], "Shop");
    assert_eq!(document["info"]["version"], "1.0.0");
    assert_eq!(index["summary"], "List the orders of the shop.");
    assert_eq!(
        index["description"],
        "The newest come first.\n\nThey are `paginated`."
    );
    assert_eq!(index["tags"], json!(["list", "orders"]));
    assert_eq!(index["operationId"], "orders.index");
    assert_eq!(index["security"], json!([{ "bearer": [] }]));
    assert_eq!(
        index["responses"]["200"]["content"]["application/json"]["schema"],
        json!({ "type": "array", "items": { "$ref": "#/components/schemas/Order" } })
    );
    assert_eq!(index["responses"]["200"]["description"], "OK");
    assert_eq!(
        paths["/orders"].as_object().unwrap().len(),
        1,
        "HEAD is not listed"
    );

    assert_eq!(store["summary"], "Create an order.");
    assert_eq!(store.get("description"), None);
    assert_eq!(
        store["parameters"],
        json!([
            {
                "name": "id",
                "in": "path",
                "required": true,
                "schema": { "type": "integer", "format": "uint64", "minimum": 0 },
                "description": "The id of the order.",
            },
            {
                "name": "page",
                "in": "query",
                "required": false,
                "schema": { "type": ["integer", "null"], "format": "uint32", "minimum": 0 },
            },
            {
                "name": "x-signature",
                "in": "header",
                "required": true,
                "schema": { "type": "string" },
            },
        ])
    );
    assert_eq!(
        store["requestBody"],
        json!({
            "required": true,
            "content": { "application/json": { "schema": { "$ref": "#/components/schemas/NewOrder" } } },
        })
    );
    assert_eq!(
        store["responses"]["201"]["description"],
        "An order, as the API returns it."
    );
    assert_eq!(
        store["responses"]["204"],
        json!({ "description": "Nothing changed." })
    );
    assert_eq!(
        store["responses"]["404"],
        json!({
            "description": "Not Found",
            "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Exception" } } },
        })
    );
    assert_eq!(
        store["responses"]["422"]["content"]["application/json"]["schema"],
        json!({ "$ref": "#/components/schemas/ValidationError" })
    );

    let show = &paths["/orders/{id}"]["get"];

    assert_eq!(show["deprecated"], true);
    assert_eq!(show.get("summary"), None);
    assert_eq!(
        show["parameters"],
        json!([{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }])
    );
    assert_eq!(
        show["responses"],
        json!({ "200": { "description": "Default Response" } })
    );

    assert_eq!(
        paths["/health"]["get"]["summary"],
        "Tell if the server is up"
    );
    assert_eq!(paths["/health"]["get"]["description"], "Answers `ok`.");
    assert_eq!(paths.get("/webhooks"), None);
    assert_eq!(paths["/search"]["get"]["operationId"], "search.get");
    assert_eq!(paths["/search"]["post"]["operationId"], "search.post");
    assert!(paths["/files/*"]["get"].is_object());

    let components = &document["components"];

    assert_eq!(
        components["schemas"]["NewOrder"]["description"],
        "A new order."
    );
    assert!(components["schemas"]["Order"].is_object());
    assert!(components["schemas"]["Exception"].is_object());
    assert!(components["schemas"]["ValidationError"].is_object());
    assert_eq!(
        components["securitySchemes"]["bearer"],
        json!({ "type": "http", "scheme": "bearer" })
    );
}

#[tokio::test]
async fn takes_the_info_from_the_app() {
    Config::set("app.name", "Orders").unwrap();
    Config::set("app.description", "Create and follow orders.").unwrap();
    Config::set("openapi.servers", vec!["https://api.example.com"]).unwrap();
    Config::set(
        "openapi.tags",
        vec![OpenApiTag::new("orders").description("The orders.")],
    )
    .unwrap();
    Config::set("openapi.security", vec!["bearer"]).unwrap();
    Config::set(
        "openapi.external_docs",
        Some(ExternalDocs::new("https://example.com/docs")),
    )
    .unwrap();

    let document = Server::get_swagger();

    assert_eq!(
        document["info"],
        json!({ "title": "Orders", "version": "1.0.0", "description": "Create and follow orders." })
    );
    assert_eq!(
        document["servers"],
        json!([{ "url": "https://api.example.com" }])
    );
    assert_eq!(
        document["tags"],
        json!([{ "name": "orders", "description": "The orders." }])
    );
    assert_eq!(document["security"], json!([{ "bearer": [] }]));
    assert_eq!(
        document["externalDocs"],
        json!({ "url": "https://example.com/docs" })
    );
    assert_eq!(document["paths"], json!({}));
}

#[tokio::test]
async fn gives_the_document_in_yaml() {
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));

    let yaml = Server::get_swagger_yaml().unwrap();

    assert!(yaml.starts_with("openapi: \"3.1.0\"\n"), "{yaml}");
    assert!(yaml.contains("/health:"), "{yaml}");
}

#[derive(Debug, Validate)]
struct NewAvatar {
    pub name: String,
    #[validate(image)]
    pub avatar: UploadedFile,
    pub photos: Option<Vec<UploadedFile>>,
}

#[derive(RouteSchema)]
struct StoreAvatar {
    body: NewAvatar,
}

#[tokio::test]
async fn a_body_with_files_is_a_form() {
    Route::post("/avatars", async |ctx: Context<StoreAvatar>| {
        ctx.response.send(())
    });
    Route::post("/notes", async |ctx: Context<AddNote>| {
        ctx.response.send(())
    });

    let document = Server::get_swagger();
    let avatars = &document["paths"]["/avatars"]["post"]["requestBody"]["content"];
    let notes = &document["paths"]["/notes"]["post"]["requestBody"]["content"];
    let schema = &document["components"]["schemas"]["NewAvatar"]["properties"];

    assert!(avatars.get("multipart/form-data").is_some(), "{avatars}");
    assert!(notes.get("application/json").is_some(), "{notes}");
    assert_eq!(
        schema["avatar"],
        json!({ "type": "string", "format": "binary" })
    );
}

#[derive(Debug, Validate)]
struct Note {
    pub text: String,
}

#[derive(RouteSchema)]
struct AddNote {
    body: Note,
}

#[derive(Debug, Validate)]
struct StatusFilter {
    pub status: Option<String>,
}

#[derive(Debug, Validate)]
struct Search {
    pub page: Option<u32>,
    pub filter: Option<StatusFilter>,
}

#[derive(RouteSchema)]
struct SearchOrders {
    query: Search,
}

#[tokio::test]
async fn an_object_of_the_query_is_sent_with_brackets() {
    Route::get("/orders", async |ctx: Context<SearchOrders>| {
        ctx.response.send(())
    });

    let document = Server::get_swagger();
    let parameters = document["paths"]["/orders"]["get"]["parameters"]
        .as_array()
        .unwrap()
        .clone();
    let named = |name: &str| {
        parameters
            .iter()
            .find(|parameter| parameter["name"] == name)
            .unwrap()
            .clone()
    };

    assert_eq!(named("filter")["style"], "deepObject");
    assert_eq!(named("filter")["explode"], true);
    assert!(named("page").get("style").is_none());
}
