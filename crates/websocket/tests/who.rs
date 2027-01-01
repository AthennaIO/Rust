//! How the method knows who connected: the session, or a signed URL. Apart from the other
//! tests, as `Env::set()` reads the configuration again.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_websocket::prelude::*;

const KEY: &str = "base64:MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE=";

#[tokio::test]
async fn the_method_reads_the_session_and_the_data_of_the_middlewares() {
    Env::set("APP_KEY", KEY);
    WebSocket::route("/me", async |ctx: Context, socket: Socket| {
        let user: Option<u64> = ctx.session.get("user_id")?;
        // A change would be lost, as the session was saved.
        let change = ctx.session.put("user_id", 8).unwrap_err();

        assert_eq!(change.code, "E_SESSION_SAVED");

        let role = ctx.data.get::<String>("role")?;

        socket.send(json!({ "user": user, "role": *role })).await?;

        Ok(())
    })
    .middleware("session")
    .middleware(async |ctx: Context| {
        ctx.data.set("role", "admin".to_string());

        Ok(())
    });
    Route::get("/before", async |ctx: Context| {
        ctx.response.send(json!(ctx.session.previous_url()?))
    })
    .middleware("session");

    let request = TestRequest::new();

    request
        .get("/me")
        .with_session(json!({ "user_id": 7 }))
        .websocket()
        .await
        .assert_receives(json!({ "user": 7, "role": "admin" }))
        .await;

    // A WebSocket is not a page to go back to.
    let before = request.get("/before").await;

    before.assert_status_code(200);
    assert!(!before.text().contains("/me"));
}

#[tokio::test]
async fn a_signed_url_opens_one_connection_and_says_who_it_is() {
    Env::set("APP_KEY", KEY);
    WebSocket::route("/signed/:id", async |ctx: Context, socket: Socket| {
        let user: Option<u64> = ctx.request.query("user")?;

        socket.send(json!({ "user": user })).await?;

        Ok(())
    })
    .name("signed.live")
    .middleware("signed_url");

    let params = json!({ "id": 7, "user": 42 });
    let url = Route::single_use_signed_url("signed.live", Duration::from_secs(30), params).unwrap();
    let path = &url[url.find("/signed").unwrap()..];
    let request = TestRequest::new();

    request
        .get(path)
        .websocket()
        .await
        .assert_receives(json!({ "user": 42 }))
        .await;

    // The second connection of the same URL, a changed one, and one without a signature.
    for wrong in [
        path.to_string(),
        path.replace("user=42", "user=43"),
        "/signed/7".to_string(),
    ] {
        request.get(&wrong).websocket().await.assert_refused(403);
    }
}
