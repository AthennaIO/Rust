//! The files of a folder, in `http.static_files`, served when no route has the path.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;

/// A temporary folder, deleted at the end of the test.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A folder of its own, with `app.js`, `.well-known/security.txt`, `docs/index.html` and
/// `build/app.css`.
fn public() -> Folder {
    let root = std::env::temp_dir().join(format!("athenna-static-{}", Uuid::new_v4()));

    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::write(root.join("app.js"), "console.log('Ana')").unwrap();
    std::fs::create_dir_all(root.join(".well-known")).unwrap();
    std::fs::write(
        root.join(".well-known/security.txt"),
        "Contact: ana@example.com",
    )
    .unwrap();
    std::fs::write(root.join("docs/index.html"), "<h1>Docs</h1>").unwrap();
    std::fs::write(root.join("build/app.css"), "body{}").unwrap();
    Config::set("http.static_files.root", root.to_str().unwrap()).unwrap();

    Folder(root)
}

#[tokio::test]
async fn a_file_is_served_under_the_prefix() {
    let _folder = public();

    let request = TestRequest::new();
    let response = request.get("/public/app.js").await;

    response
        .assert_status_code(200)
        .assert_header_contains(json!({
            "content-type": "text/javascript; charset=utf-8",
            "content-length": "18",
            "cache-control": "public, max-age=0",
            "accept-ranges": "bytes",
        }))
        .assert_header_contains_key("etag")
        .assert_header_contains_key("last-modified");
    assert_eq!(response.text(), "console.log('Ana')");

    request.get("/app.js").await.assert_status_code(404);
    request.get("/publicapp.js").await.assert_status_code(404);
    request
        .get("/public/missing.js")
        .await
        .assert_status_code(404);
    request.post("/public/app.js").await.assert_status_code(404);

    // A folder answers with its `index.html`.
    assert_eq!(request.get("/public/docs").await.text(), "<h1>Docs</h1>");
    assert_eq!(request.get("/public/docs/").await.text(), "<h1>Docs</h1>");
}

#[tokio::test]
async fn the_prefix_may_be_the_root() {
    let _folder = public();
    Config::set("http.static_files.prefix", "/").unwrap();

    TestRequest::new()
        .get("/app.js")
        .await
        .assert_status_code(200);
}

#[tokio::test]
async fn a_route_with_the_same_path_wins() {
    let _folder = public();
    Route::get("/public/app.js", async |ctx: Context| {
        ctx.response.send("from the route")
    });
    Route::get("/public/docs/*", async |ctx: Context| {
        ctx.response.send("any doc")
    });

    let request = TestRequest::new();

    assert_eq!(request.get("/public/app.js").await.text(), "from the route");
    assert_eq!(
        request.get("/public/docs/index.html").await.text(),
        "any doc"
    );
    assert_eq!(request.get("/public/build/app.css").await.text(), "body{}");
}

#[tokio::test]
async fn paths_out_of_the_folder_and_links_that_leave_it_are_not_served() {
    let root = public();
    let outside = Folder(std::env::temp_dir().join(format!("athenna-outside-{}", Uuid::new_v4())));

    std::fs::create_dir_all(&outside.0).unwrap();
    std::fs::write(outside.0.join("secret.txt"), "a secret").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.0.join("secret.txt"), root.0.join("link.txt")).unwrap();

    let request = TestRequest::new();

    for url in [
        "/public/../Cargo.toml",
        "/public/%2e%2e/Cargo.toml",
        "/public/docs/..%2f..%2fCargo.toml",
        "/public/docs/%2e%2e/%2e%2e/Cargo.toml",
        "/public/link.txt",
    ] {
        request.get(url).await.assert_status_code(404);
    }
}

#[tokio::test]
async fn dotfiles_are_served_unless_the_configuration_says_otherwise() {
    let _folder = public();
    let request = TestRequest::new();

    assert_eq!(
        request.get("/public/.well-known/security.txt").await.text(),
        "Contact: ana@example.com"
    );

    Config::set("http.static_files.dotfiles", Dotfiles::Deny).unwrap();
    request
        .get("/public/.well-known/security.txt")
        .await
        .assert_status_code(403);
    // The answer does not tell which ones exist.
    request.get("/public/.env").await.assert_status_code(403);

    Config::set("http.static_files.dotfiles", Dotfiles::Ignore).unwrap();
    request
        .get("/public/.well-known/security.txt")
        .await
        .assert_status_code(404);
}

#[tokio::test]
async fn a_route_with_a_star_wins_over_the_files() {
    let _folder = public();
    Route::get("/*", async |ctx: Context| {
        ctx.response.html("<div id=app></div>")
    });

    let request = TestRequest::new();

    assert_eq!(
        request.get("/public/app.js").await.text(),
        "<div id=app></div>"
    );
    assert_eq!(request.get("/orders/7").await.text(), "<div id=app></div>");

    // HEAD follows what GET answers.
    let head = request.head("/public/app.js").await;

    assert_eq!(
        head.header("content-type"),
        Some("text/html; charset=utf-8")
    );
}

#[tokio::test]
async fn a_browser_that_has_the_file_receives_a_304() {
    let _folder = public();

    let request = TestRequest::new();
    let first = request.get("/public/app.js").await;
    let etag = first.header("etag").unwrap().to_string();
    let modified = first.header("last-modified").unwrap().to_string();

    let again = request
        .get("/public/app.js")
        .header("if-none-match", &etag)
        .await;

    again
        .assert_status_code(304)
        .assert_header_contains(json!({ "etag": etag }));
    assert_eq!(again.text(), "");

    request
        .get("/public/app.js")
        .header("if-modified-since", &modified)
        .await
        .assert_status_code(304);
    request
        .get("/public/app.js")
        .header("if-none-match", "\"another\"")
        .header("if-modified-since", &modified)
        .await
        .assert_status_code(200);
}

#[tokio::test]
async fn a_range_answers_a_part_of_the_file() {
    let _folder = public();

    let request = TestRequest::new();
    let part = request
        .get("/public/app.js")
        .header("range", "bytes=0-6")
        .await;

    part.assert_status_code(206).assert_header_contains(json!({
        "content-range": "bytes 0-6/18",
        "content-length": "7",
    }));
    assert_eq!(part.text(), "console");

    let last = request
        .get("/public/app.js")
        .header("range", "bytes=-5")
        .await;

    assert_eq!(last.text(), "Ana')");

    request
        .get("/public/app.js")
        .header("range", "bytes=100-")
        .await
        .assert_status_code(416)
        .assert_header_contains(json!({ "content-range": "bytes */18" }));

    // A range of another version of the file answers the whole file.
    request
        .get("/public/app.js")
        .header("range", "bytes=0-6")
        .header("if-range", "\"another\"")
        .await
        .assert_status_code(200);
}

#[tokio::test]
async fn head_says_the_size_without_the_body() {
    let _folder = public();

    let response = TestRequest::new().head("/public/app.js").await;

    response
        .assert_status_code(200)
        .assert_header_contains(json!({ "content-length": "18" }));
    assert_eq!(response.text(), "");
}

#[tokio::test]
async fn the_cache_of_a_path_comes_from_its_pattern() {
    let _folder = public();
    Config::set(
        "http.static_files.cache",
        vec![
            (
                "/build/*",
                CacheHeaders::new().public().max_age(365.days()).immutable(),
            ),
            ("*", CacheHeaders::new().no_cache()),
        ],
    )
    .unwrap();

    let request = TestRequest::new();

    request
        .get("/public/build/app.css")
        .await
        .assert_header_contains(json!({ "cache-control": "public, max-age=31536000, immutable" }));
    request
        .get("/public/app.js")
        .await
        .assert_header_contains(json!({ "cache-control": "no-cache" }));
}

#[tokio::test]
async fn the_global_middlewares_run_for_the_files() {
    let _folder = public();
    Server::middleware(async |ctx: Context| {
        ctx.response.header("X-Area", "public");

        Ok(())
    });

    TestRequest::new()
        .get("/public/app.js")
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({
            "x-area": "public",
            "x-content-type-options": "nosniff",
            "x-ratelimit-remaining": "999",
        }))
        .assert_header_contains_key("x-request-id");
    assert!(Route::list().is_empty());
}

#[tokio::test]
async fn off_serves_nothing() {
    let _folder = public();
    Config::set("http.static_files.enabled", false).unwrap();

    TestRequest::new()
        .get("/public/app.js")
        .await
        .assert_status_code(404);
}
