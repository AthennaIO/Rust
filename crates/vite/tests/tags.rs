//! The tags of the entrypoints, from the build and from the Vite server.

mod support;

use athenna_config::Config;
use athenna_ioc::prelude::*;
use athenna_view::prelude::*;
use athenna_vite::ViteProvider;
use athenna_vite::prelude::*;
use serde_json::json;
use support::{build, server};

#[test]
fn the_build_writes_the_styles_then_the_scripts_then_the_preloads() {
    build();

    assert_eq!(
        Vite::tags(["resources/app/app.tsx"]).unwrap(),
        [
            r#"<link rel="stylesheet" href="/public/assets/format-Cc33Dd44.css">"#,
            r#"<link rel="stylesheet" href="/public/assets/shared-Gg77Hh88.css">"#,
            r#"<link rel="stylesheet" href="/public/assets/app-Ii99Jj00.css">"#,
            r#"<script type="module" integrity="sha384-app" src="/public/assets/app-B1cD2eF3.js"></script>"#,
            r#"<link rel="modulepreload" integrity="sha384-format" href="/public/assets/format-Aa11Bb22.js">"#,
            r#"<link rel="modulepreload" href="/public/assets/shared-Ee55Ff66.js">"#,
        ]
        .join("\n")
    );
}

#[test]
fn an_entrypoint_of_styles_is_a_link() {
    build();

    assert_eq!(
        Vite::tags(["resources/app/site.css"]).unwrap(),
        r#"<link rel="stylesheet" href="/public/assets/site-Kk12Ll34.css">"#
    );
}

#[test]
fn two_entrypoints_write_what_they_share_once() {
    build();

    let tags = Vite::tags(["resources/app/app.tsx", "resources/app/app.tsx"]).unwrap();

    assert_eq!(tags.matches("app-B1cD2eF3.js").count(), 1);
    assert_eq!(tags.matches("shared-Gg77Hh88.css").count(), 1);
}

#[test]
fn a_cdn_checks_the_hash_of_a_style_with_crossorigin() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("manifest.json");

    std::fs::write(
        &file,
        r#"{"a.css":{"file":"a.css","integrity":"sha384-a","isEntry":true}}"#,
    )
    .unwrap();
    build();
    Config::set("vite.manifest_file", file.display().to_string()).unwrap();
    Config::set("vite.assets_url", "https://cdn.example.com/").unwrap();

    assert_eq!(
        Vite::tags(["a.css"]).unwrap(),
        r#"<link rel="stylesheet" crossorigin="anonymous" integrity="sha384-a" href="https://cdn.example.com/a.css">"#
    );
}

#[test]
fn a_new_build_is_read_without_starting_again() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("manifest.json");
    let write = |name: &str, second: u64| {
        std::fs::write(&file, format!(r#"{{"a.ts":{{"file":"{name}"}}}}"#)).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(second))
            .unwrap();
    };

    build();
    Config::set("vite.manifest_file", file.display().to_string()).unwrap();
    write("a-1.js", 1);
    assert_eq!(Vite::asset("a.ts").unwrap(), "/public/assets/a-1.js");
    write("a-2.js", 2);
    assert_eq!(Vite::asset("a.ts").unwrap(), "/public/assets/a-2.js");
}

#[test]
fn the_vite_server_writes_its_client_before_the_scripts() {
    build();
    let _server = server();

    assert_eq!(
        Vite::tags(["resources/app/app.tsx", "resources/app/app.scss"]).unwrap(),
        [
            r#"<link rel="stylesheet" href="http://localhost:5173/resources/app/app.scss">"#,
            r#"<script type="module" src="http://localhost:5173/@vite/client"></script>"#,
            r#"<script type="module" src="http://localhost:5173/resources/app/app.tsx"></script>"#,
        ]
        .join("\n")
    );
    assert_eq!(
        Vite::react_refresh(),
        r#"<script type="module" src="http://localhost:5173/__athenna/react-refresh.js"></script>"#
    );
    assert_eq!(
        Vite::asset("resources/app/logo.png").unwrap(),
        "http://localhost:5173/resources/app/logo.png"
    );
}

#[test]
fn the_build_is_back_when_the_vite_server_stops() {
    build();
    let server = server();

    assert!(Vite::server_url().is_some());
    drop(server);
    assert_eq!(Vite::server_url(), None);
    assert_eq!(Vite::react_refresh(), "");
    assert!(
        Vite::asset("resources/app/logo.png")
            .unwrap()
            .starts_with("/public")
    );
}

#[test]
fn without_a_build_and_without_the_server_the_error_tells_what_to_run() {
    build();
    Config::set("vite.manifest_file", "tests/fixtures/nothing.json").unwrap();

    let error = athenna_common::Exception::from(Vite::tags(["a.ts"]).unwrap_err());

    assert_eq!(error.code, "E_VITE_MANIFEST");
    assert!(error.message.contains("npx vite build"));
}

#[tokio::test]
async fn the_error_of_a_template_tells_what_to_run() {
    build();
    ViteProvider.register().await.unwrap();

    let render = async |text: &str| View::render_raw(text, ()).await.unwrap_err().to_string();

    assert!(render("@vite('a.ts')").await.contains("npx vite build"));
    assert!(render("{{ asset('a.png') }}").await.contains("entrypoints"));
    Config::set("vite.manifest_file", "tests/fixtures/nothing.json").unwrap();
    assert!(render("@vite('a.ts')").await.contains("Run `npx vite`"));
}

#[test]
fn a_file_that_is_not_in_the_build_is_an_error_with_its_path() {
    build();

    assert_eq!(
        Vite::asset("resources/app/missing.png").unwrap_err(),
        ViteError::NotInManifest {
            path: "resources/app/missing.png".into()
        }
    );
}

#[test]
fn off_the_tags_are_empty_and_an_asset_keeps_its_path() {
    build();
    Config::set("vite.manifest_file", "tests/fixtures/nothing.json").unwrap();
    Config::set("vite.enabled", false).unwrap();

    assert_eq!(Vite::tags(["resources/app/app.tsx"]).unwrap(), "");
    assert_eq!(
        Vite::asset("resources/app/logo.png").unwrap(),
        "/public/assets/resources/app/logo.png"
    );
}

#[tokio::test]
async fn a_template_has_the_tags_and_the_assets() {
    build();
    ViteProvider.register().await.unwrap();

    let html = View::render_raw(
        "@viteReactRefresh()\n@vite('resources/app/admin.ts')\n{{ asset('resources/app/logo.png') }}",
        (),
    )
    .await
    .unwrap();

    assert_eq!(
        html.trim(),
        "<script type=\"module\" src=\"/public/assets/admin-Zx81Kq0w.js\"></script>\n/public/assets/logo-Dk3Pq9Za.png"
    );
}

#[tokio::test]
async fn a_template_gives_each_kind_of_tag_its_nonce() {
    build();
    let _server = server();
    ViteProvider.register().await.unwrap();

    let html = View::render_raw(
        "@viteReactRefresh({ nonce })\n@vite(['a.ts', 'a.css'], { nonce, 'data-x': '\"' })",
        json!({ "nonce": { "script": "one", "style": "two" } }),
    )
    .await
    .unwrap();

    assert!(html.contains(r#"<meta property="csp-nonce" nonce="two">"#));
    assert!(html.contains(r#"nonce="one" src="http://localhost:5173/__athenna/react-refresh.js""#));
    assert!(html.contains(r#"nonce="one" src="http://localhost:5173/@vite/client""#));
    assert!(html.contains(r#"data-x="&quot;" nonce="one" src="http://localhost:5173/a.ts""#));
    assert!(html.contains(r#"nonce="two" href="http://localhost:5173/a.css""#));
}

#[test]
fn the_attributes_of_the_application_come_after_the_ones_of_the_configuration() {
    build();
    Config::set(
        "vite.script_attributes",
        ViteConfig::attributes([("defer", true), ("async", true)]),
    )
    .unwrap();
    Vite::script_attributes(|_| ViteConfig::attributes([("async", false)]));

    assert_eq!(
        Vite::tags(["resources/app/admin.ts"]).unwrap(),
        r#"<script type="module" defer src="/public/assets/admin-Zx81Kq0w.js"></script>"#
    );
}
