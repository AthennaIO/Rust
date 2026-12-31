//! A form of a page that fails its validation goes back to the page, with its errors and
//! what the user typed.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::ExceptionHandler;
use athenna_http::prelude::*;
use athenna_validator::prelude::*;

const KEY: &str = "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=";

#[derive(Debug, Validate)]
struct SignUp {
    #[validate(email)]
    email: String,
    #[validate(min_length(12))]
    password: Password,
}

fn setup(driver: &str) {
    Env::set("APP_KEY", KEY);
    Config::clear();
    Config::set("app.environment", "test").unwrap();
    Config::set("app.debug", true).unwrap();
    Config::set("http.session.driver", driver).unwrap();
    Route::group(|| {
        Route::get("/sign-up", async |ctx: Context| {
            ctx.response.send(json!({
                "errors": ctx.session.get::<Value>("errors")?,
                "email": ctx.request.old::<String>("email")?,
                "password": ctx.request.old::<String>("password")?,
            }))
        });
        Route::post("/sign-up", async |ctx: Context| {
            SignUp::validate(ctx.request.body().clone()).await?;

            ctx.response.redirect_to("/welcome")
        });
    })
    .middleware("session");
}

/// A form fails, goes back with its errors and what the user typed, the page shows them,
/// and the next page no longer has them.
async fn a_form_goes_back_with_its_errors() {
    let request = TestRequest::new();

    request
        .post("/sign-up")
        .from("/sign-up")
        .field("email", "ana")
        .field("password", "short")
        .field("_token", "a token")
        .await
        .assert_status_code(302)
        .assert_redirect_back_with_errors(&["email", "password"])
        .assert_session_has_input("email", "ana")
        .assert_session_missing_input("password")
        .assert_session_missing_input("_token");

    let page = request
        .post("/sign-up")
        .from("/sign-up")
        .field("email", "ana")
        .field("password", "short")
        .follow_redirects()
        .await;
    let body = page.assert_status_code(200).json();

    assert_eq!(body["email"], "ana");
    assert_eq!(body["password"], Value::Null);
    assert!(
        body["errors"]["email"][0]
            .as_str()
            .unwrap()
            .contains("email"),
        "{body}"
    );
    assert_eq!(body["errors"]["password"].as_array().unwrap().len(), 1);

    // Flashed: the next page does not have them.
    request
        .get("/sign-up")
        .await
        .assert_body_deep_equal(json!({ "errors": null, "email": null, "password": null }));
}

#[tokio::test]
async fn a_form_goes_back_with_its_errors_in_the_cookie() {
    setup("cookie");
    a_form_goes_back_with_its_errors().await;
}

#[tokio::test]
async fn a_form_goes_back_with_its_errors_in_the_memory() {
    setup("memory");
    a_form_goes_back_with_its_errors().await;
}

#[tokio::test]
async fn a_form_goes_back_with_its_errors_in_a_file() {
    let dir = std::env::temp_dir().join(format!("athenna-forms-{}", Uuid::new_v4()));

    setup("file");
    Config::set("http.session.dir", dir.to_str().unwrap()).unwrap();
    a_form_goes_back_with_its_errors().await;
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn a_client_that_asks_for_json_gets_the_422() {
    setup("cookie");
    Route::post("/api/sign-up", async |ctx: Context| {
        SignUp::validate(ctx.request.body().clone()).await?;

        ctx.response.send(())
    });

    let request = TestRequest::new();
    let form = |pending: PendingRequest| {
        pending
            .from("/sign-up")
            .body(json!({ "email": "ana", "password": "short" }))
    };

    form(
        request
            .post("/sign-up")
            .header("Accept", "application/json"),
    )
    .await
    .assert_status_code(422)
    .assert_body_contains(json!({ "code": "E_VALIDATION_ERROR" }));
    form(
        request
            .post("/sign-up")
            .header("Accept", "application/vnd.api+json"),
    )
    .await
    .assert_status_code(422);
    form(
        request
            .post("/sign-up")
            .header("X-Requested-With", "XMLHttpRequest"),
    )
    .await
    .assert_status_code(422);
    // A script that asks for a page gets the page.
    form(
        request
            .post("/sign-up")
            .header("X-Requested-With", "XMLHttpRequest")
            .header("Accept", "text/html"),
    )
    .await
    .assert_status_code(302);
    // Without a session, the errors have nowhere to go.
    form(request.post("/api/sign-up"))
        .await
        .assert_status_code(422);
}

#[tokio::test]
async fn going_back_never_leaves_the_application() {
    setup("cookie");
    Route::group(|| {
        Route::get("/orders", async |ctx: Context| ctx.response.send(()));
        Route::post("/newsletter", async |ctx: Context| {
            ctx.response.redirect_back()
        });
    })
    .middleware("session");
    Route::post("/plain", async |ctx: Context| ctx.response.redirect_back());

    let request = TestRequest::new();
    let back = |referer: &str| request.post("/newsletter").header("Referer", referer);

    back("https://example.com/orders")
        .await
        .assert_redirect_to("/");
    back("http://localhost.example.com/orders")
        .await
        .assert_redirect_to("/");
    back("http://localhost@example.com/orders")
        .await
        .assert_redirect_to("/");
    back("http://localhost/orders?page=2")
        .await
        .assert_redirect_to("/orders?page=2");

    // Without a `Referer`, the last page that the session saw.
    request.get("/orders?page=3").await.assert_status_code(200);
    request
        .post("/newsletter")
        .await
        .assert_redirect_to("/orders?page=3");
    back("https://example.com/")
        .await
        .assert_redirect_to("/orders?page=3");

    // Another host of the application.
    TestRequest::new()
        .post("/newsletter")
        .header("Host", "shop.example.com")
        .from("/cart")
        .await
        .assert_redirect_back()
        .assert_redirect_to("http://shop.example.com/cart");

    // Without a session, the `Referer` alone.
    request
        .post("/plain")
        .from("/blog")
        .await
        .assert_redirect_back();
    request.post("/plain").await.assert_redirect_to("/");
}

#[derive(Debug, Validate)]
struct Search {
    #[validate(min_length(3))]
    q: String,
}

#[derive(RouteSchema)]
struct SearchSchema {
    query: Search,
}

#[tokio::test]
async fn a_get_that_fails_never_goes_back_to_itself() {
    setup("cookie");
    Route::group(|| {
        Route::get("/search", async |ctx: Context<SearchSchema>| {
            ctx.response.send(json!({ "q": ctx.request.queries().q }))
        });
        Route::get("/", async |ctx: Context<SearchSchema>| {
            ctx.response.send(())
        });
    })
    .middleware("session");

    let request = TestRequest::new();

    request
        .get("/search?q=a")
        .from("/search?q=a")
        .await
        .assert_status_code(422);
    request
        .get("/search?q=ab")
        .from("/search?q=abc")
        .await
        .assert_redirect_back_with_errors(&["q"]);
    // Without a `Referer` nor a page before, `/`.
    TestRequest::new()
        .get("/search?q=a")
        .await
        .assert_redirect_to("/");
    // At `/` itself, the 422.
    TestRequest::new()
        .get("/?q=a")
        .await
        .assert_redirect_to("/");
    TestRequest::new().get("/").await.assert_status_code(422);
}

#[tokio::test]
async fn a_request_that_goes_back_is_never_a_page_to_go_back_to() {
    setup("cookie");
    Route::group(|| {
        Route::get("/home", async |ctx: Context| ctx.response.send(()));
        Route::get("/find", async |ctx: Context<SearchSchema>| {
            ctx.response.send(json!({ "q": ctx.request.queries().q }))
        });
        Route::get("/locale", async |ctx: Context| {
            ctx.session.put("locale", "pt-BR")?;
            ctx.response.redirect_back()
        });
    })
    .middleware("session");

    // One browser, without a `Referer`, as a typed URL.
    let request = TestRequest::new();

    request.get("/home").await.assert_status_code(200);
    request.get("/find?q=a").await.assert_redirect_to("/home");
    request.get("/find?q=b").await.assert_redirect_to("/home");
    request.get("/locale").await.assert_redirect_to("/home");
    request.get("/locale").await.assert_redirect_to("/home");
    request
        .get("/find?q=a")
        .follow_redirects()
        .await
        .assert_status_code(200);

    // A form of `GET` goes back with its query.
    request
        .get("/find?q=a")
        .from("/home")
        .await
        .assert_redirect_back_with_errors(&["q"])
        .assert_session_has_input("q", "a");
}

#[derive(Debug, Validate)]
struct Item {
    cvc: Password,
    last: String,
}

#[derive(Debug, Validate)]
#[serde(rename_all = "camelCase")]
struct NewCard {
    #[validate(min_length(3))]
    holder: String,
    pin: Password,
    backup_pin: Option<Password>,
    items: Vec<Item>,
}

#[derive(RouteSchema)]
struct AddCard {
    body: NewCard,
}

#[tokio::test]
async fn a_password_of_a_typed_route_never_goes_back() {
    setup("cookie");
    Route::post("/cards", async |ctx: Context<AddCard>| {
        ctx.response
            .send(json!({ "holder": ctx.request.body().holder }))
    })
    .middleware("session");

    TestRequest::new()
        .post("/cards")
        .from("/cards/new")
        .body(json!({
            "holder": "A",
            "pin": "1234",
            "backupPin": "5678",
            "items": [{ "cvc": "123", "last": "4242" }],
        }))
        .await
        .assert_redirect_back_with_errors(&["holder"])
        .assert_session_has_input("holder", "A")
        .assert_session_has_input("items", json!([{ "last": "4242" }]))
        .assert_session_missing_input("pin")
        .assert_session_missing_input("backupPin");
}

#[derive(Debug, Validate)]
struct Page {
    #[validate(min(1))]
    page: u32,
}

#[derive(RouteSchema)]
struct AddCardOnPage {
    body: NewCard,
    query: Page,
}

#[tokio::test]
async fn a_password_of_a_valid_body_never_goes_back_either() {
    setup("cookie");
    Route::group(|| {
        Route::post("/cards/paged", async |ctx: Context<AddCardOnPage>| {
            ctx.response
                .send(json!({ "holder": ctx.request.body().holder }))
        });
        Route::post(
            "/cards/checked",
            async |_ctx: Context<AddCard>| -> Result<Response> {
                Err(Exception::new("The card was declined.")
                    .status(422)
                    .code("E_VALIDATION_ERROR"))
            },
        );
    })
    .middleware("session");

    let card = json!({
        "holder": "Ana Lima",
        "pin": "1234",
        "backupPin": "5678",
        "items": [{ "cvc": "123", "last": "4242" }],
    });

    // The body is valid, and the query fails.
    TestRequest::new()
        .post("/cards/paged?page=0")
        .from("/cards/new")
        .body(card.clone())
        .await
        .assert_redirect_back_with_errors(&["page"])
        .assert_session_has_input("holder", "Ana Lima")
        .assert_session_missing_input("pin")
        .assert_session_missing_input("backupPin")
        .assert_session_has_input("items", json!([{ "last": "4242" }]));
    // The body is valid, and the method fails.
    TestRequest::new()
        .post("/cards/checked")
        .from("/cards/new")
        .body(card)
        .await
        .assert_redirect_back()
        .assert_session_has_input("holder", "Ana Lima")
        .assert_session_missing_input("pin")
        .assert_session_missing_input("backupPin");
}

#[tokio::test]
async fn the_hidden_fields_and_the_files_never_go_back() {
    setup("cookie");
    Config::set("http.session.dont_flash", ["card.number", "ssn"]).unwrap();

    TestRequest::new()
        .post("/sign-up")
        .from("/sign-up")
        .field("email", "ana")
        .field("ssn", "123-45-6789")
        .field("card[number]", "4242424242424242")
        .field("card[holder]", "Ana Lima")
        .field("current_password", "old")
        .field("passwordConfirmation", "short")
        .file("avatar", "ana.png", vec![0x89, b'P', b'N', b'G'])
        .await
        .assert_redirect_back_with_errors(&["email"])
        .assert_session_has_input("card", json!({ "holder": "Ana Lima" }))
        .assert_session_missing_input("ssn")
        .assert_session_missing_input("current_password")
        .assert_session_missing_input("passwordConfirmation")
        .assert_session_missing_input("avatar");
}

#[tokio::test]
async fn what_does_not_fit_in_the_cookie_goes_away_and_the_errors_stay() {
    setup("cookie");

    TestRequest::new()
        .post("/sign-up")
        .from("/sign-up")
        .field("email", "x".repeat(5000))
        .await
        .assert_status_code(302)
        .assert_redirect_back_with_errors(&["email"])
        .assert_session_missing_input("email");
}

struct Handler;

impl ExceptionHandler for Handler {
    async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
        if ctx.error.code == "E_NOT_FOUND_ERROR" {
            return ctx.response.status(404).html("<h1>Not here</h1>");
        }

        HttpExceptionHandler.handle(ctx).await
    }
}

#[tokio::test]
async fn a_handler_of_the_project_that_falls_back_goes_back_too() {
    setup("memory");
    HttpKernel::register_exception_handler(Handler);

    TestRequest::new()
        .post("/sign-up")
        .from("/sign-up")
        .field("email", "ana")
        .await
        .assert_redirect_back_with_errors(&["email"]);
}

#[tokio::test]
async fn old_needs_a_session() {
    setup("cookie");
    Route::get("/plain", async |ctx: Context| {
        ctx.response
            .send(json!({ "email": ctx.request.old::<String>("email")? }))
    });

    TestRequest::new()
        .get("/plain")
        .await
        .assert_status_code(500)
        .assert_body_contains(json!({ "code": "E_NO_SESSION" }));
}

#[tokio::test]
async fn following_stops_at_another_site() {
    setup("cookie");
    Route::post("/pay", async |ctx: Context| {
        ctx.response.redirect_to("https://pay.example.com/checkout")
    });
    Route::post("/hops", async |ctx: Context| {
        ctx.response.redirect_to("/pay-later")
    });
    Route::get("/pay-later", async |ctx: Context| {
        ctx.response.redirect_to("http://localhost/paid")
    });
    Route::get("/paid", async |ctx: Context| {
        ctx.response.send(json!({ "paid": true }))
    });

    TestRequest::new()
        .post("/pay")
        .follow_redirects()
        .await
        .assert_redirect_to("https://pay.example.com/checkout");
    TestRequest::new()
        .post("/hops")
        .follow_redirects()
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "paid": true }));
}

#[cfg(feature = "view")]
#[tokio::test]
async fn a_view_shows_the_errors_and_what_the_user_typed() {
    setup("cookie");
    athenna_view::View::create_template(
        "sign-up-form",
        "<input name=\"email\" value=\"{{ old.email ?? '' }}\">\n@if(errors.email)\n<p>{{ errors.email[0] }}</p>\n@end\n",
    );
    Route::get("/form", async |ctx: Context| {
        ctx.response.view("sign-up-form", json!({})).await
    })
    .middleware("session");

    let request = TestRequest::new();

    let empty = request.get("/form").await.text();

    assert!(
        empty.starts_with("<input name=\"email\" value=\"\">") && !empty.contains("<p>"),
        "{empty}"
    );

    let html = request
        .post("/sign-up")
        .from("/form")
        .field("email", "<b>ana</b>")
        .field("password", "a long enough password")
        .follow_redirects()
        .await
        .text();

    assert!(
        html.starts_with("<input name=\"email\" value=\"&lt;b&gt;ana&lt;/b&gt;\">")
            && html.contains("<p>The email"),
        "{html}"
    );
}
