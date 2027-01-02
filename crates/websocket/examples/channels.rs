//! A server with channels. The tests of `js/websocket-browser` talk to it, and a page may
//! too: `cargo run -p athenna-websocket --example channels --features channels,validator`.

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_validator::prelude::*;
use athenna_websocket::prelude::*;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};

/// The account `blocked` loses the access when `/disconnect/blocked` is called.
static IS_BLOCKED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Serialize, Validate)]
struct Move {
    #[validate(max(100))]
    x: u32,
}

/// The token is the name of the person, as this is only an example.
async fn auth(ctx: Context) -> Result<()> {
    let Some(token) = ctx.request.header("authorization") else {
        return Err(UnauthorizedException::new("Send a token."));
    };

    let user = token.replace("Bearer ", "");

    if user == "blocked" && IS_BLOCKED.load(Ordering::Acquire) {
        return Err(UnauthorizedException::new("The account is blocked."));
    }

    ctx.data.set("user", user);

    Ok(())
}

fn channels() {
    WebSocket::identify(async |ctx: Context| Ok(ctx.data.get::<String>("user").ok()));
    WebSocket::public("news");
    WebSocket::channel("orders.:id", async |ctx: Context| {
        Ok(ctx.request.param::<u64>("id")? < 100)
    })
    .middleware(auth)
    .on("move", async |ctx: ChannelContext, to: Move| {
        ctx.others().send("moved", &to).await?;

        Ok(json!({ "order": ctx.param::<u64>("id")?, "x": to.x }))
    })
    .whispers();
    WebSocket::presence("rooms.:id", async |ctx: Context| {
        let user = ctx.data.get::<String>("user")?;

        Ok(Some(Member::new(&*user, json!({ "name": *user }))))
    })
    .middleware(auth);
}

#[tokio::main]
async fn main() -> Result<()> {
    Env::set(
        "APP_KEY",
        "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=",
    );
    Config::set("http.trusted_hosts", vec!["127.0.0.1", "localhost"])?;
    channels();

    // Anyone may send here, which only an example for tests does.
    Route::post("/send/:channel/:event", async |ctx: Context| {
        let channel: String = ctx.request.param("channel")?;
        let event: String = ctx.request.param("event")?;

        WebSocket::to(channel)
            .except(&ctx)
            .send(&event, ctx.request.body())
            .await?;

        ctx.response.send(())
    });
    Route::post("/disconnect/:user", async |ctx: Context| {
        let user: String = ctx.request.param("user")?;

        IS_BLOCKED.fetch_or(user == "blocked", Ordering::AcqRel);
        WebSocket::disconnect(user).await?;
        ctx.response.send(())
    });
    Route::get("/", async |ctx: Context| {
        ctx.response.html("<!doctype html><title>Channels</title>")
    });

    let port = env("PORT", 3000);

    Server::listen().host("127.0.0.1").port(port).await?;
    println!("ready");
    tokio::signal::ctrl_c().await?;
    Server::close().await;

    Ok(())
}
