//! Taking a person out of the channels: a logout, another device, and an old signature.

#![allow(clippy::unwrap_used, missing_docs)]

use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_websocket::prelude::*;

const KEY: &str = "base64:MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE=";

async fn auth(ctx: Context) -> Result<()> {
    let Some(user) = ctx.session.get::<u64>("user_id")? else {
        return Err(UnauthorizedException::new("Log in first."));
    };

    ctx.data.set("user_id", user);

    Ok(())
}

fn setup() {
    Env::set("APP_KEY", KEY);
    Config::set("http.session.driver", "memory").unwrap();
    Route::group(|| {
        WebSocket::channel("orders.:id", async |_: Context| Ok(true)).middleware(auth);
        WebSocket::presence("rooms.:id", async |ctx: Context| {
            Ok(Some(Member::new(ctx.data.get::<u64>("user_id")?, ())))
        })
        .middleware(auth);
        Route::post("/login/:user", async |ctx: Context| {
            ctx.session.regenerate()?;
            ctx.session
                .put("user_id", ctx.request.param::<u64>("user")?)?;
            ctx.response.send(())
        });
        Route::post("/refresh", async |ctx: Context| {
            ctx.session.regenerate()?;
            ctx.response.send(())
        });
        Route::get("/id", async |ctx: Context| {
            ctx.response.send(ctx.session.id()?)
        });
        Route::post("/logout", async |ctx: Context| {
            ctx.session.invalidate()?;
            ctx.response.send(())
        });
        Route::post("/flush", async |ctx: Context| {
            ctx.session.flush()?;
            ctx.response.send(())
        });
    })
    .middleware("session");
    WebSocket::public("news");
}

fn identify() {
    WebSocket::identify(async |ctx: Context| Ok(ctx.data.get::<u64>("user_id").ok()));
}

/// A browser with its own cookies, where the person is logged in.
async fn browser(user: u64) -> TestRequest {
    let browser = TestRequest::new();

    browser
        .post(&format!("/login/{user}"))
        .await
        .assert_status_code(200);
    browser
}

async fn next(socket: &mut TestSocket) -> Option<Value> {
    let message = tokio::time::timeout(Duration::from_secs(5), socket.receive())
        .await
        .unwrap();

    message.unwrap().map(|message| message.json().unwrap())
}

/// A connection in no channel, and its id.
async fn open() -> (TestSocket, String) {
    let mut socket = TestRequest::new()
        .get("/websocket/app/key")
        .websocket()
        .await;
    let greeting = next(&mut socket).await.unwrap();
    let data: Value = serde_json::from_str(greeting["data"].as_str().unwrap()).unwrap();

    (socket, data["socket_id"].as_str().unwrap().to_string())
}

/// The signature that lets a connection enter `orders.7`.
async fn sign(browser: &TestRequest, id: &str) -> Value {
    let response = browser
        .post("/websocket/channels/orders/7")
        .body(json!({ "socket_id": id }))
        .await;

    response.assert_status_code(200);
    response.json()
}

async fn subscribe(socket: &mut TestSocket, grant: &Value) -> Option<Value> {
    let data = json!({ "channel": "private-orders.7", "auth": grant["auth"] });

    socket
        .send(json!({ "event": "pusher:subscribe", "data": data }))
        .await
        .unwrap();
    next(socket).await
}

#[tokio::test]
async fn a_logout_closes_only_the_connections_of_its_browser() {
    setup();

    let computer = browser(7).await;
    let phone = browser(7).await;
    let mut order = computer.join("orders.7").await;
    let mut room = computer.join("rooms.3").await;
    let mut on_phone = phone.join("orders.7").await;

    computer.post("/logout").await.assert_status_code(200);
    order.assert_disconnected().await;
    room.assert_disconnected().await;
    WebSocket::to("orders.7").send("paid", 1).await.unwrap();
    on_phone.assert_receives("paid", 1).await;
    computer.join("orders.7").await.assert_refused(401);
}

#[tokio::test]
async fn a_flush_ends_the_session_too() {
    setup();

    let computer = browser(7).await;
    let mut order = computer.join("orders.7").await;

    computer.post("/flush").await.assert_status_code(200);
    order.assert_disconnected().await;
}

#[tokio::test]
async fn a_session_with_a_new_id_stays_and_its_logout_still_closes() {
    setup();

    let computer = browser(7).await;
    let mut order = computer.join("orders.7").await;

    computer.post("/refresh").await.assert_status_code(200);
    WebSocket::to("orders.7").send("paid", 1).await.unwrap();
    order.assert_receives("paid", 1).await;

    computer.post("/logout").await.assert_status_code(200);
    order.assert_disconnected().await;
}

#[tokio::test]
async fn disconnect_closes_every_browser_of_the_person_and_of_nobody_else() {
    setup();
    identify();

    let computer = browser(7).await;
    let mut first = computer.join("orders.7").await;
    let mut second = browser(7).await.join("rooms.3").await;
    let mut other = browser(8).await.join("rooms.3").await;
    let mut news = TestRequest::new().join("news").await;

    WebSocket::disconnect(7).await.unwrap();
    first.assert_disconnected().await;
    second.assert_disconnected().await;
    other
        .assert_receives("pusher_internal:member_removed", json!({ "user_id": "7" }))
        .await;
    news.assert_receives_nothing().await;

    // Who still has the access comes back.
    let mut back = computer.join("orders.7").await;

    back.assert_joined();
    back.assert_receives_nothing().await;
}

#[tokio::test]
async fn an_old_signature_opens_nothing_after_the_disconnect() {
    setup();
    identify();

    let computer = browser(7).await;
    let (mut socket, id) = open().await;
    let grant = sign(&computer, &id).await;

    WebSocket::disconnect(7).await.unwrap();
    assert!(subscribe(&mut socket, &grant).await.is_none());
    assert_eq!(socket.close_code(), Some(4200));
}

#[tokio::test]
async fn an_old_signature_opens_nothing_after_the_logout() {
    setup();

    let computer = browser(7).await;
    let (mut socket, id) = open().await;
    let grant = sign(&computer, &id).await;

    computer.post("/logout").await.assert_status_code(200);
    assert!(subscribe(&mut socket, &grant).await.is_none());
    assert_eq!(socket.close_code(), Some(4200));
}

#[tokio::test]
async fn an_old_signature_follows_the_new_id_of_the_session() {
    setup();

    let computer = browser(7).await;
    let (mut socket, id) = open().await;
    let grant = sign(&computer, &id).await;

    computer.post("/refresh").await.assert_status_code(200);

    let answer = subscribe(&mut socket, &grant).await.unwrap();

    assert_eq!(answer["event"], "pusher_internal:subscription_succeeded");
    computer.post("/logout").await.assert_status_code(200);
    assert!(next(&mut socket).await.is_none());
}

#[tokio::test]
async fn the_signature_does_not_show_the_session_and_nobody_changes_its_owner() {
    setup();
    identify();

    let computer = browser(7).await;
    let (mut socket, id) = open().await;
    let grant = sign(&computer, &id).await;
    let auth = grant["auth"].as_str().unwrap();
    let parts: Vec<&str> = auth.split(':').collect();
    let session = computer.get("/id").await.text();

    assert_eq!(parts.len(), 4);
    assert_eq!(session.trim_matches('"').len(), 40);
    assert!(!auth.contains(session.trim_matches('"')), "{auth}");

    let anonymous = json!({ "auth": format!("{}:::{}", parts[0], parts[3]) });
    let answer = subscribe(&mut socket, &anonymous).await.unwrap();

    assert_eq!(answer["event"], "pusher:subscription_error");
}

#[tokio::test]
async fn disconnect_needs_to_know_who_the_people_are() {
    setup();

    let error = WebSocket::disconnect(7).await.unwrap_err();

    assert_eq!(error.code, "E_CHANNEL_NOT_IDENTIFIED");
}
