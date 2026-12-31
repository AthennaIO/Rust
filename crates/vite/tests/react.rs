//! The render of React in the server. The program is a script of the shell, so the tests do
//! not need Node.js.
#![cfg(unix)]

mod support;

use std::time::Duration;

use athenna_common::HttpClient;
use athenna_config::Config;
use athenna_ioc::prelude::*;
use athenna_vite::ViteProvider;
use athenna_vite::prelude::*;
use serde_json::json;
use support::{build, server};

#[allow(clippy::unwrap_used)]
fn program() {
    build();
    Config::set("vite.ssr.node", "sh").unwrap();
    Config::set("vite.ssr.file", "tests/fixtures/ssr.sh").unwrap();
    Config::set("vite.ssr.timeout", Duration::from_secs(5)).unwrap();
}

#[tokio::test]
async fn one_program_answers_every_render() {
    program();

    let first = React::render("createApp", ("/",)).await.unwrap();
    let second = React::render("createApp", json!(["/"])).await.unwrap();

    assert!(first.starts_with("<p>"));
    assert_eq!(first, second);
}

#[tokio::test]
async fn an_answer_out_of_order_goes_to_who_asked() {
    program();
    React::render("createApp", ()).await.unwrap();

    let (first, second) = tokio::join!(React::render("held", ()), React::render("release", ()));

    assert_eq!(first.unwrap(), "first");
    assert_eq!(second.unwrap(), "second");
}

#[tokio::test]
async fn the_error_of_a_component_does_not_stop_the_program() {
    program();

    let before = React::render("createApp", ()).await.unwrap();

    assert_eq!(
        React::render("broken", ()).await.unwrap_err(),
        ViteError::Render {
            method: "broken".into(),
            message: "Error: broken on purpose".into()
        }
    );
    assert_eq!(React::render("createApp", ()).await.unwrap(), before);
}

#[tokio::test]
async fn a_program_that_stops_starts_again() {
    program();

    let before = React::render("createApp", ()).await.unwrap();

    assert_eq!(
        React::render("crash", ()).await.unwrap_err(),
        ViteError::Stopped
    );
    assert_ne!(React::render("createApp", ()).await.unwrap(), before);
}

#[tokio::test]
async fn a_program_that_does_not_answer_is_replaced() {
    program();

    let before = React::render("createApp", ()).await.unwrap();

    Config::set("vite.ssr.timeout", Duration::from_millis(200)).unwrap();
    assert_eq!(
        React::render("slow", ()).await.unwrap_err(),
        ViteError::Timeout {
            method: "slow".into()
        }
    );
    Config::set("vite.ssr.timeout", Duration::from_secs(5)).unwrap();
    // The old one may still take the next line while it is killed.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_ne!(React::render("createApp", ()).await.unwrap(), before);
}

#[tokio::test]
async fn the_shutdown_stops_the_program_and_a_new_render_starts_it() {
    program();

    let before = React::render("createApp", ()).await.unwrap();

    ViteProvider.shutdown().await.unwrap();
    assert_ne!(React::render("createApp", ()).await.unwrap(), before);
}

#[tokio::test]
async fn without_the_program_or_node_the_error_tells_what_is_missing() {
    program();
    Config::set("vite.ssr.file", "tests/fixtures/nothing.mjs").unwrap();

    let error = React::render("createApp", ()).await.unwrap_err();

    assert!(error.to_string().contains("nothing.mjs` does not exist"));

    Config::set("vite.ssr.file", "tests/fixtures/ssr.sh").unwrap();
    Config::set("vite.ssr.node", "athenna-no-node").unwrap();
    tokio::time::sleep(Duration::from_millis(1100)).await;

    let error = React::render("createApp", ()).await.unwrap_err();

    assert!(error.to_string().contains("`athenna-no-node`"));
}

#[tokio::test]
async fn off_nothing_renders_and_no_program_starts() {
    program();
    Config::set("vite.ssr.file", "tests/fixtures/nothing.mjs").unwrap();
    Config::set("vite.enabled", false).unwrap();

    assert_eq!(React::render("createApp", ()).await.unwrap(), "");
}

#[tokio::test]
async fn a_program_that_is_not_the_one_of_vite_does_not_start() {
    program();
    Config::set("vite.ssr.node", "true").unwrap();

    let error = React::render("createApp", ()).await.unwrap_err();

    assert!(matches!(error, ViteError::Start { reason } if reason.contains("it stopped with")));
}

#[tokio::test]
async fn while_the_vite_server_runs_it_is_the_one_that_renders() {
    build();
    let _server = server();
    let http = HttpClient::fake().with(
        "localhost:5173/__athenna/ssr",
        json!({ "html": "<p>dev</p>" }),
    );

    let html = React::render_from("resources/app/admin.tsx", "createApp", ("/",))
        .await
        .unwrap();

    assert_eq!(html, "<p>dev</p>");
    http.assert_sent_count(1);
}
