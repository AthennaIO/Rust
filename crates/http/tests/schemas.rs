//! The `RouteSchema` of a route: the parts it validates and the answers it filters.
#![allow(clippy::unwrap_used, dead_code)]

use std::collections::HashMap;

use athenna_common::prelude::*;
use athenna_http::prelude::*;
use athenna_validator::prelude::*;
use serde::Serialize;

#[derive(Debug, Validate)]
struct OrderParams {
    pub id: u64,
}

#[derive(Debug, Validate)]
struct OrderQuery {
    pub page: Option<u32>,
}

#[derive(Debug, Validate)]
struct NewItem {
    #[validate(min_length(2))]
    pub name: String,
    pub quantity: u32,
}

#[derive(Debug, Validate)]
struct Signed {
    #[serde(rename = "x-signature")]
    pub signature: String,
}

#[derive(Serialize, Schema)]
struct Address {
    pub city: String,
}

/// A user, as everybody may see it.
#[derive(Serialize, Schema)]
struct PublicUser {
    pub id: u64,
    pub name: String,
    pub address: Option<Address>,
    pub friends: Vec<Friend>,
}

#[derive(Serialize, Schema)]
struct Friend {
    pub name: String,
}

#[derive(Serialize, Schema)]
struct Problem {
    pub message: String,
}

#[derive(RouteSchema)]
#[response(201, body = PublicUser)]
#[response("4xx", body = Problem)]
#[response(default, body = Problem)]
struct AddItem {
    params: OrderParams,
    query: OrderQuery,
    body: NewItem,
    headers: Signed,
}

#[derive(RouteSchema)]
#[response(200, body = PublicUser)]
struct ShowUser;

fn user() -> Value {
    json!({
        "id": 7,
        "name": "Ana",
        "password_hash": "secret",
        "address": { "city": "Lima", "zip": "15001" },
        "friends": [{ "name": "Lima", "token": "secret" }],
    })
}

#[tokio::test]
async fn reads_every_part_with_its_type() {
    // `CheckItem` has no answers, so the body goes as the route writes it.
    Route::post("/orders/:id/items", async |ctx: Context<CheckItem>| {
        let request = &ctx.request;

        ctx.response.status(201).send(json!({
            "id": request.params().id,
            "name": request.body().name,
            "quantity": request.body().quantity,
            "page": request.queries().page,
            "signature": request.headers().signature,
        }))
    });

    TestRequest::new()
        .post("/orders/7/items")
        .query("page", "2")
        .header("X-Signature", "abc")
        .body(json!({ "name": "Pen", "quantity": "3" }))
        .await
        .assert_status_code(201)
        .assert_body_deep_equal(json!({
            "id": 7,
            "name": "Pen",
            "quantity": 3,
            "page": 2,
            "signature": "abc",
        }));
}

#[derive(Debug, Validate)]
struct Publish {
    pub published: bool,
}

#[derive(Debug, Validate)]
#[serde(rename_all = "camelCase")]
struct WithProfile {
    pub with_profile: bool,
}

#[derive(Debug, Validate)]
#[serde(rename_all = "camelCase")]
struct SyncProfile {
    #[validate(trim, min_length(2))]
    pub name: String,
    pub sync_profile: bool,
}

#[derive(Debug, Validate)]
struct ProfileHeader {
    #[serde(rename = "x-with-profile")]
    pub with_profile: bool,
}

#[derive(RouteSchema)]
struct PublishUser {
    params: Publish,
    query: WithProfile,
    body: SyncProfile,
    headers: ProfileHeader,
}

#[tokio::test]
async fn every_accessor_reads_the_validated_values() {
    Route::post(
        "/users/:published/:slug",
        async |ctx: Context<PublishUser>| {
            let request = &ctx.request;

            ctx.response.send(json!({
                "name": request.input::<String>("name")?,
                "body": request.input::<bool>("syncProfile")?,
                "role": request.input::<String>("role")?,
                "only": request.only(["name", "role"]),
                "header": request.header("x-with-profile"),
                "host": request.header("host").is_some(),
                "param": request.param::<bool>("published")?,
                "slug": request.param::<String>("slug")?,
                "query": request.query::<bool>("withProfile")?,
            }))
        },
    )
    .interceptor(async |ctx: Context| {
        Ok(json!({ "data": ctx.response.body(), "intercepted": ctx.request.body()["name"] }))
    });

    TestRequest::new()
        .post("/users/true/ana")
        .query("withProfile", "1")
        .header("X-With-Profile", "false")
        .body(json!({ "name": "  Ana  ", "syncProfile": "true", "role": "admin" }))
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({
            "data": {
                "name": "Ana",
                "body": true,
                "role": null,
                "only": { "name": "Ana" },
                "header": "false",
                "host": true,
                "param": true,
                "slug": "ana",
                "query": true,
            },
            "intercepted": "Ana",
        }));
}

#[derive(RouteSchema)]
struct CheckItem {
    params: OrderParams,
    query: OrderQuery,
    body: NewItem,
    headers: Signed,
}

#[tokio::test]
async fn gives_the_problems_of_every_part_in_one_422() {
    Route::post("/orders/:id/items", async |ctx: Context<CheckItem>| {
        ctx.response.send(())
    });

    let response = TestRequest::new()
        .post("/orders/abc/items")
        .body(json!({ "name": "P" }))
        .await;

    response.assert_status_code(422);

    let body = response.json();
    let places: Vec<(&str, &str)> = body["details"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| {
            (
                problem["in"].as_str().unwrap(),
                problem["field"].as_str().unwrap(),
            )
        })
        .collect();

    assert_eq!(body["code"], "E_VALIDATION_ERROR");
    assert_eq!(
        places,
        [
            ("body", "name"),
            ("body", "quantity"),
            ("headers", "x-signature"),
            ("params", "id"),
        ]
    );
    assert_eq!(
        body["details"][0]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["message", "rule", "field", "in", "meta"]
    );
}

struct Down;

impl ValidationRule<String> for Down {
    async fn validate(&self, _: &String, _: &mut Field) -> Result<()> {
        Err(Exception::new("The database is down."))
    }
}

#[derive(Debug, Validate)]
struct Slug {
    #[validate(use(Down))]
    pub slug: String,
}

#[derive(Debug, Validate)]
struct Named {
    pub name: String,
}

#[derive(RouteSchema)]
struct CheckSlug {
    params: Slug,
    body: Named,
}

#[tokio::test]
async fn a_rule_that_cannot_run_is_the_answer() {
    Route::post("/slugs/:slug", async |ctx: Context<CheckSlug>| {
        ctx.response.send(())
    });

    let response = TestRequest::new().post("/slugs/ana").body(json!({})).await;

    response.assert_status_code(500);
    assert_eq!(response.json()["code"], "E_INTERNAL_SERVER");
}

#[tokio::test]
async fn sends_only_the_fields_of_the_type_of_the_status() {
    Route::get("/users/:id", async |ctx: Context<ShowUser>| {
        ctx.response.send(user())
    });

    TestRequest::new()
        .get("/users/7")
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({
            "id": 7,
            "name": "Ana",
            "address": { "city": "Lima" },
            "friends": [{ "name": "Lima" }],
        }));
}

#[tokio::test]
async fn a_body_that_does_not_fit_is_sent_as_it_is() {
    Route::get("/users/:id", async |ctx: Context<ShowUser>| {
        ctx.response
            .send(json!({ "id": "seven", "name": "Ana", "password_hash": "secret" }))
    });

    TestRequest::new()
        .get("/users/7")
        .await
        .assert_body_deep_equal(json!({ "id": "seven", "name": "Ana", "password_hash": "secret" }));
}

#[tokio::test]
async fn finds_the_schema_by_the_status_then_the_range_then_default() {
    Route::post("/orders/:id/items", async |ctx: Context<AddItem>| {
        let status: u16 = ctx.request.queries().page.map_or(201, |page| page as u16);

        ctx.response.status(status).send(json!({
            "message": "No.",
            "stack": "secret",
            "id": 1,
            "name": "Ana",
            "address": null,
            "friends": [],
        }))
    })
    .middleware(async |ctx: Context| {
        if ctx.request.header("x-signature") == Some("none") {
            ctx.response
                .status(401)
                .send(json!({ "message": "Sign it.", "stack": "secret" }))?;
        }

        Ok(())
    });

    let request = TestRequest::new();
    let call = |page: u16| {
        request
            .post(&format!("/orders/7/items?page={page}"))
            .header("X-Signature", "abc")
            .body(json!({ "name": "Pen", "quantity": 1 }))
    };

    call(201)
        .await
        .assert_body_deep_equal(json!({ "id": 1, "name": "Ana", "address": null, "friends": [] }));
    call(409)
        .await
        .assert_body_deep_equal(json!({ "message": "No." }));
    call(503)
        .await
        .assert_body_deep_equal(json!({ "message": "No." }));
    // A range covers the failures of validation too, as a 422.
    request
        .post("/orders/abc/items")
        .await
        .assert_status_code(422)
        .assert_body_deep_equal(json!({ "message": "Validation failure" }));
    request
        .post("/orders/7/items")
        .header("X-Signature", "none")
        .await
        .assert_status_code(401)
        .assert_body_deep_equal(json!({ "message": "Sign it." }));
}

#[derive(RouteSchema)]
#[response(404, body = Problem)]
struct FindOrder {
    params: OrderParams,
}

#[tokio::test]
async fn the_answer_of_an_error_passes_through_its_type() {
    Route::get("/orders/:id", async |ctx: Context<FindOrder>| {
        Err::<Response, _>(NotFoundException::new(format!(
            "No order {}.",
            ctx.request.params().id
        )))
    });

    TestRequest::new()
        .get("/orders/7")
        .await
        .assert_status_code(404)
        .assert_body_deep_equal(json!({ "message": "No order 7." }));
}

#[tokio::test]
async fn an_interceptor_changes_the_body_after_it() {
    Route::get("/users/:id", async |ctx: Context<ShowUser>| {
        ctx.response.send(user())
    })
    .interceptor(async |ctx: Context| Ok(json!({ "data": ctx.response.body(), "extra": true })));

    TestRequest::new()
        .get("/users/7")
        .await
        .assert_body_deep_equal(json!({
            "data": { "id": 7, "name": "Ana", "address": { "city": "Lima" }, "friends": [{ "name": "Lima" }] },
            "extra": true,
        }));
}

#[derive(Serialize, Schema)]
struct Loose {
    pub id: u64,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Serialize, Schema)]
#[serde(deny_unknown_fields)]
struct Strict {
    pub id: u64,
}

#[derive(RouteSchema)]
#[response(200, body = Loose)]
#[response(201, body = Strict)]
#[response(202, body = Vec<Friend>)]
#[response(203)]
struct Shapes;

#[tokio::test]
async fn follows_the_shape_of_the_type() {
    Route::get("/shapes/:status", async |ctx: Context<Shapes>| {
        let status: u16 = ctx.request.param("status")?;

        match status {
            202 => ctx
                .response
                .status(202)
                .send(json!([{ "name": "Ana", "age": 30 }])),
            203 => ctx
                .response
                .status(203)
                .send(json!({ "id": 1, "plan": "pro" })),
            status => ctx
                .response
                .status(status)
                .send(json!({ "id": 1, "plan": "pro" })),
        }
    });

    let request = TestRequest::new();

    request
        .get("/shapes/200")
        .await
        .assert_body_deep_equal(json!({ "id": 1, "plan": "pro" }));
    request
        .get("/shapes/201")
        .await
        .assert_body_deep_equal(json!({ "id": 1, "plan": "pro" }));
    request
        .get("/shapes/202")
        .await
        .assert_body_deep_equal(json!([{ "name": "Ana" }]));
    request
        .get("/shapes/203")
        .await
        .assert_body_deep_equal(json!({ "id": 1, "plan": "pro" }));
}

#[derive(RouteSchema)]
#[response(201, body = Friend)]
struct StoreFriend {
    body: NewItem,
}

#[controller]
struct FriendController;

#[controller]
impl FriendController {
    /// Add a friend.
    pub async fn store(&self, ctx: Context<StoreFriend>) -> Result<Response> {
        ctx.response
            .status(201)
            .send(json!({ "name": ctx.request.body().name, "token": "secret" }))
    }

    pub async fn index(&self, ctx: Context) -> Result<Response> {
        ctx.response
            .send(json!([{ "name": "Ana", "token": "secret" }]))
    }
}

#[tokio::test]
async fn each_method_of_a_resource_has_its_own_schema() {
    Route::resource::<FriendController>("friends").tags(["friends"]);

    let request = TestRequest::new();

    request
        .post("/friends")
        .body(json!({ "name": "P" }))
        .await
        .assert_status_code(422);
    request
        .post("/friends")
        .body(json!({ "name": "Lima", "quantity": 1 }))
        .await
        .assert_status_code(201)
        .assert_body_deep_equal(json!({ "name": "Lima" }));
    request
        .get("/friends")
        .await
        .assert_body_deep_equal(json!([{ "name": "Ana", "token": "secret" }]));

    let document = Server::get_swagger();
    let store = &document["paths"]["/friends"]["post"];

    assert_eq!(store["summary"], "Add a friend.");
    assert_eq!(store["tags"], json!(["friends"]));
    assert_eq!(store["operationId"], "FriendController.store");
    assert!(store["responses"]["422"].is_object());
    assert_eq!(
        document["paths"]["/friends"]["get"]["tags"],
        json!(["friends"])
    );
}
