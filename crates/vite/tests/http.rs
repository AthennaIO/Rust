//! What the package changes in `http`: the policy while the Vite server runs, and the cache
//! of the build.
#![cfg(feature = "http")]

mod support;

use athenna_config::Config;
use athenna_http::prelude::*;
use athenna_ioc::prelude::*;
use athenna_vite::ViteProvider;
use support::{build, server};

const CSP: &str = "content-security-policy";

async fn policy(path: &str) -> String {
    TestRequest::new()
        .get(path)
        .await
        .header(CSP)
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn the_policy_allows_the_vite_server_only_while_it_runs() {
    build();
    ViteProvider.boot().await.unwrap();
    Route::get("/", async |ctx: Context| ctx.response.send("home"));
    Route::get("/own", async |ctx: Context| ctx.response.send("own"))
        .helmet(Helmet::new().content_security_policy(Csp::empty().default_src(["'self'"])));

    let before = policy("/").await;

    assert!(!before.contains("localhost"));

    let server = server();
    let during = policy("/").await;

    assert!(during.contains("script-src 'self' http://localhost:5173"));
    assert!(during.contains("ws://localhost:5173"));
    assert_eq!(policy("/own").await, "default-src 'self'");

    drop(server);
    assert_eq!(policy("/").await, before);
}

#[tokio::test]
async fn a_policy_that_is_off_stays_off() {
    build();
    Config::set("http.helmet.content_security_policy", None::<Csp>).unwrap();
    ViteProvider.boot().await.unwrap();
    Route::get("/", async |ctx: Context| ctx.response.send("home"));

    let _server = server();

    assert_eq!(policy("/").await, "");
}

#[tokio::test]
async fn the_browsers_keep_the_files_with_a_hash_and_not_the_manifest() {
    let public = tempfile::tempdir().unwrap();
    let assets = public.path().join("assets");

    std::fs::create_dir_all(assets.join(".vite")).unwrap();
    std::fs::copy(
        "tests/fixtures/manifest.json",
        assets.join(".vite/manifest.json"),
    )
    .unwrap();
    std::fs::write(assets.join("app-B1cD2eF3.js"), "app").unwrap();
    std::fs::write(assets.join("robots.txt"), "robots").unwrap();
    build();
    Config::set("vite.manifest_file", None::<String>).unwrap();
    Config::set("vite.build_directory", assets.display().to_string()).unwrap();
    Config::set("http.static_files.root", public.path()).unwrap();
    ViteProvider.boot().await.unwrap();

    let cache = async |path: &str| {
        TestRequest::new()
            .get(path)
            .await
            .header("cache-control")
            .unwrap_or_default()
            .to_string()
    };

    assert_eq!(
        cache("/public/assets/app-B1cD2eF3.js").await,
        "public, max-age=31536000, immutable"
    );
    assert_eq!(
        cache("/public/assets/robots.txt").await,
        "public, max-age=0"
    );
    assert_eq!(
        cache("/public/assets/.vite/manifest.json").await,
        "public, max-age=0"
    );
}
