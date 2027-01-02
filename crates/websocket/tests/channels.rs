//! The channels: who enters, who receives, and what the browsers send. In memory.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::missing_errors_doc,
    missing_docs
)]

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_validator::prelude::*;
use athenna_websocket::prelude::*;
use serde::Serialize;

#[path = "support/handler.rs"]
mod handler;

use handler::{keep_errors, was_reported};

const KEY: &str = "base64:MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE=";

#[derive(Debug, Serialize, Validate)]
pub struct Move {
    #[validate(max(100))]
    pub x: u32,
}

#[controller]
pub struct BoardChannel;

impl BoardChannel {
    pub async fn join(&self, ctx: Context) -> Result<Option<Member>> {
        let board: u64 = ctx.request.param("id")?;
        let user = ctx.data.get::<String>("user")?;

        Ok((board < 100).then(|| Member::new(&*user, json!({ "name": format!("User {user}") }))))
    }

    pub async fn moved(&self, ctx: ChannelContext, to: Move) -> Result<Value> {
        let board: u64 = ctx.param("id")?;
        let by = ctx.member().map(|member| member.id().to_string());

        ctx.others().send("moved", &to).await?;

        Ok(json!({ "board": board, "by": by, "x": to.x }))
    }

    pub async fn fails(&self, _: ChannelContext) -> Result<()> {
        Err(Exception::new("the secret of the move"))
    }
}

/// Who it is comes from the token, as in a route.
async fn auth(ctx: Context) -> Result<()> {
    let Some(token) = ctx.request.header("authorization") else {
        return Err(UnauthorizedException::new("Send a token."));
    };

    ctx.data.set("user", token.replace("Bearer ", ""));

    Ok(())
}

fn setup() {
    Env::set("APP_KEY", KEY);
    Config::set("app.debug", false).unwrap();
    keep_errors();
    Route::group(|| {
        WebSocket::channel("boards.:id", BoardChannel::join)
            .on("move", BoardChannel::moved)
            .on("fail", BoardChannel::fails)
            .on("panic", async |_: ChannelContext| -> Result<()> {
                panic!("a panic")
            });
        WebSocket::presence("rooms.:id", BoardChannel::join);
        WebSocket::channel("boards.new", async |_: Context| Ok(true)).whispers();
    })
    .prefix("/api")
    .middleware(auth);
    WebSocket::public("news");
}

fn user(name: &str) -> TestRequest {
    TestRequest::new().authorize(format!("Bearer {name}"))
}

#[tokio::test]
async fn the_middleware_and_the_join_say_who_enters() {
    setup();

    user("1").join("boards.7").await.assert_joined();
    TestRequest::new()
        .join("boards.7")
        .await
        .assert_refused(401);
    user("1").join("boards.100").await.assert_refused(403);
    TestRequest::new().join("news").await.assert_joined();
}

#[tokio::test]
async fn an_event_reaches_only_who_is_in_the_channel() {
    setup();

    let mut first = user("1").join("boards.7").await;
    let mut second = user("2").join("boards.7").await;
    let mut other = user("3").join("boards.8").await;

    WebSocket::to("boards.7")
        .send("paid", json!({ "total": 42 }))
        .await
        .unwrap();

    first.assert_receives("paid", json!({ "total": 42 })).await;
    second.assert_receives("paid", json!({ "total": 42 })).await;
    other.assert_receives_nothing().await;

    let id = first.id().to_string();

    Route::post("/pay", async |ctx: Context| {
        WebSocket::to("boards.7")
            .except(&ctx)
            .send("paid", 1)
            .await?;

        ctx.response.send(())
    });
    user("1").post("/pay").header("X-Socket-ID", id).await;
    second.assert_receives("paid", 1).await;
    first.assert_receives_nothing().await;
    WebSocket::assert_sent("boards.7", "paid", 1);
}

#[tokio::test]
async fn a_method_receives_a_valid_message_and_answers() {
    setup();

    let mut first = user("1").join("boards.7").await;
    let mut second = user("2").join("boards.7").await;
    let answer = first.request("move", json!({ "x": 10 })).await;

    assert_eq!(answer["data"], json!({ "board": 7, "by": "1", "x": 10 }));
    second.assert_receives("moved", json!({ "x": 10 })).await;

    let wrong = first.request("move", json!({ "x": 101 })).await;

    assert_eq!(wrong["error"]["status"], 422);
    assert_eq!(wrong["error"]["details"][0]["field"], "x");
    second.assert_receives_nothing().await;
}

#[tokio::test]
async fn an_error_of_a_method_is_logged_and_hidden_and_the_connection_stays() {
    setup();

    let mut board = user("1").join("boards.7").await;

    for event in ["fail", "panic"] {
        let answer = board.request(event, ()).await;

        assert_eq!(answer["error"]["code"], "E_INTERNAL_SERVER", "{event}");
    }

    assert!(was_reported("the secret of the move").await);
    assert!(was_reported("a panic").await);
    assert_eq!(
        board.request("move", json!({ "x": 1 })).await["data"]["x"],
        1
    );

    let unknown = board.request("typing", ()).await;

    assert_eq!(unknown["error"]["code"], "E_CHANNEL_EVENT");
}

#[tokio::test]
async fn browsers_whisper_only_where_it_is_allowed() {
    setup();

    // The fixed name wins over `boards.:id`, in the route and in the socket.
    let mut first = user("1").join("boards.new").await;
    let mut second = user("2").join("boards.new").await;

    first.send("typing", json!({ "on": true })).await;
    second
        .assert_receives("client-typing", json!({ "on": true }))
        .await;
    first.assert_receives_nothing().await;
}

#[tokio::test]
async fn a_presence_channel_shows_each_person_once() {
    setup();

    let mut ana = user("ana").join("rooms.3").await;

    ana.assert_members(&["ana"]);

    let lima = user("lima").join("rooms.3").await;
    let other_tab = user("lima").join("rooms.3").await;

    lima.assert_members(&["ana", "lima"]);
    other_tab.assert_members(&["ana", "lima"]);

    let info = json!({ "user_id": "lima", "user_info": { "name": "User lima" } });

    ana.assert_receives("pusher_internal:member_added", info)
        .await;
    ana.assert_receives_nothing().await;
    assert_eq!(WebSocket::to("rooms.3").members().await.unwrap().len(), 2);

    drop(other_tab);
    ana.assert_receives_nothing().await;
    drop(lima);
    ana.assert_receives(
        "pusher_internal:member_removed",
        json!({ "user_id": "lima" }),
    )
    .await;
}

#[tokio::test]
async fn the_routes_show_the_channels_and_openapi_does_not() {
    setup();

    let routes = json!(Route::list());
    let urls: Vec<&str> = routes
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|route| route["url"].as_str())
        .collect();

    // Without the prefix of the group.
    for url in [
        "/websocket/app/:key",
        "/websocket/channels/boards/:id",
        "/websocket/channels/news",
    ] {
        assert!(urls.contains(&url), "{url} is not in {urls:?}");
    }

    let document = json!(Server::get_swagger()).to_string();

    assert!(!document.contains("/websocket/"), "{document}");
}

#[tokio::test]
async fn two_channels_with_the_same_name_do_not_start() {
    setup();
    Route::register().unwrap();
    WebSocket::presence("boards.:board", async |_: Context| Ok(None));

    let error = Route::register().unwrap_err();

    assert!(
        error.message.contains("/websocket/channels/boards/:id"),
        "{}",
        error.message
    );
}

#[tokio::test]
async fn sending_to_what_is_not_a_channel_is_an_error() {
    setup();

    let error = WebSocket::to("nothing.7")
        .send("paid", ())
        .await
        .unwrap_err();

    assert_eq!(error.code, "E_CHANNEL_NOT_FOUND");

    let error = WebSocket::to("boards.7")
        .send("pusher:x", ())
        .await
        .unwrap_err();

    assert_eq!(error.code, "E_CHANNEL_EVENT");

    let error = WebSocket::to("boards.7").members().await.unwrap_err();

    assert_eq!(error.code, "E_CHANNEL_NOT_PRESENCE");
}
