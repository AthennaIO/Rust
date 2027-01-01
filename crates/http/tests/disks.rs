//! The disks of `fs` with a `mount`, served after the routes and the files of `public/`.
#![cfg(feature = "storage")]
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_storage::{DiskConfig, SignedUrlMethod, Storage, StorageError};

const KEY: &str = "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=";

/// A folder of its own, deleted at the end.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("athenna-disks-{}", Uuid::new_v4()));

        std::fs::create_dir_all(&path).unwrap();

        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A private disk under `/documents` and a public one under `/avatars`.
async fn setup() -> (Folder, Folder) {
    let documents = Folder::new();
    let avatars = Folder::new();

    Env::set("APP_KEY", KEY);
    Config::clear();
    Config::set("app.environment", "test").unwrap();
    Config::set("app.url", "https://example.com").unwrap();
    Config::set(
        "storage.disks.documents",
        DiskConfig::fs(&documents.0).mount("/documents"),
    )
    .unwrap();
    Config::set(
        "storage.disks.avatars",
        DiskConfig::fs(&avatars.0).mount("avatars/").public(),
    )
    .unwrap();

    let disk = Storage::disk("documents").unwrap();

    disk.put("reports/2026 q1.pdf", "%PDF-1.7").await.unwrap();
    disk.put("page.html", "<script>alert(1)</script>")
        .await
        .unwrap();
    Storage::disk("avatars")
        .unwrap()
        .put("7.png", "png")
        .await
        .unwrap();

    (documents, avatars)
}

/// The path and the query of a URL of the application.
fn local(url: &str) -> String {
    url.strip_prefix("https://example.com").unwrap().to_string()
}

#[tokio::test]
async fn a_private_disk_opens_a_file_only_with_its_signed_url() {
    let _folders = setup().await;
    let disk = Storage::disk("documents").unwrap();
    let signed = disk.get_signed_url("reports/2026 q1.pdf").await.unwrap();
    let url = local(&signed.url);

    assert!(
        url.starts_with("/documents/reports/2026%20q1.pdf?expires="),
        "{url}"
    );

    let response = TestRequest::new().get(&url).await;

    response
        .assert_status_code(200)
        .assert_header_contains(json!({
            "content-type": "application/pdf",
            "cache-control": "private, no-store",
            "x-content-type-options": "nosniff",
        }));
    assert_eq!(response.text(), "%PDF-1.7");
    TestRequest::new().head(&url).await.assert_status_code(200);

    // Without the signature, or with another file, a 403 that tells nothing of the files.
    let refused = |url: String| async move {
        TestRequest::new()
            .get(&url)
            .await
            .assert_status_code(403)
            .assert_body_contains(json!({ "code": "E_INVALID_SIGNATURE" }));
    };

    refused("/documents/reports/2026%20q1.pdf".into()).await;
    refused("/documents/missing.pdf".into()).await;
    refused(url.replace("q1", "q2")).await;

    // A signed URL of a route does not open a file, nor the opposite.
    Route::get("/unsubscribe/:user", async |ctx: Context| {
        ctx.response.send(())
    })
    .name("unsubscribe")
    .middleware("signed_url");

    let route = local(&Route::signed_url("unsubscribe", json!({ "user": 7 })).unwrap());
    let signature = route.split("signature=").nth(1).unwrap();

    refused(format!("/documents/page.html?signature={signature}")).await;
    TestRequest::new()
        .get(&format!(
            "/unsubscribe/7?{}",
            url.split('?').nth(1).unwrap()
        ))
        .await
        .assert_status_code(403);
}

#[tokio::test]
async fn a_signed_url_of_a_file_expires_and_asks_how_it_is_answered() {
    let _folders = setup().await;
    let disk = Storage::disk("documents").unwrap();
    let signed = disk
        .get_signed_url("reports/2026 q1.pdf")
        .expires_in(Duration::from_secs(60))
        .content_disposition(r#"attachment; filename="q1.pdf""#)
        .response_content_type("application/octet-stream")
        .await
        .unwrap();

    TestRequest::new()
        .get(&local(&signed.url))
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({
            "content-type": "application/octet-stream",
            "content-disposition": r#"attachment; filename="q1.pdf""#,
        }));

    // One signed for a time that passed.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let past = athenna_crypt::framework::sign_url(
        "athenna:storage:v1:signed-url",
        "/documents/reports/2026%20q1.pdf",
        Some(now - 1),
    )
    .unwrap();

    TestRequest::new()
        .get(&past)
        .await
        .assert_status_code(403)
        .assert_body_contains(json!({ "code": "E_EXPIRED_SIGNATURE" }));
}

#[tokio::test]
async fn a_page_of_a_disk_is_downloaded_and_never_runs() {
    let _folders = setup().await;
    let signed = Storage::disk("documents")
        .unwrap()
        .get_signed_url("page.html")
        .await
        .unwrap();

    TestRequest::new()
        .get(&local(&signed.url))
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({
            "content-type": "application/octet-stream",
            "content-disposition": "attachment",
            "content-security-policy": "default-src 'none'; style-src 'unsafe-inline'; sandbox",
        }));
}

#[tokio::test]
async fn a_public_disk_opens_for_anybody_at_its_url() {
    let _folders = setup().await;
    let url = Storage::disk("avatars").unwrap().url("7.png").unwrap();

    assert_eq!(url, "https://example.com/avatars/7.png");
    TestRequest::new()
        .get(&local(&url))
        .await
        .assert_status_code(200)
        .assert_header_contains(json!({
            "content-type": "image/png",
            "cache-control": "public, max-age=0",
        }));
    TestRequest::new()
        .get("/avatars/8.png")
        .await
        .assert_status_code(404);

    // Writes are not served.
    TestRequest::new()
        .post("/avatars/7.png")
        .await
        .assert_status_code(404);
}

#[tokio::test]
async fn a_disk_never_serves_what_is_out_of_its_folder() {
    let (documents, avatars) = setup().await;

    std::fs::write(documents.0.join("..").join("athenna-secret.txt"), "secret").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hosts", avatars.0.join("hosts")).unwrap();
    std::fs::create_dir_all(avatars.0.join("folder")).unwrap();

    for path in [
        "/avatars/..%2Fathenna-secret.txt",
        "/avatars/%2E%2E/athenna-secret.txt",
        "/avatars/hosts",
        "/avatars/folder",
        "/avatars/",
        "/avatars",
    ] {
        let status = TestRequest::new().get(path).await.status();

        assert!(status == 404 || status == 400, "{path}: {status}");
    }

    std::fs::remove_file(documents.0.join("..").join("athenna-secret.txt")).unwrap();
}

#[tokio::test]
async fn a_route_and_a_file_of_public_come_before_a_disk_and_a_fallback_after() {
    let _folders = setup().await;
    let public = Folder::new();

    std::fs::create_dir_all(public.0.join("avatars")).unwrap();
    std::fs::write(public.0.join("avatars").join("8.png"), "public").unwrap();
    Config::set("http.static_files.root", public.0.to_str().unwrap()).unwrap();
    Config::set("http.static_files.prefix", "/").unwrap();
    Route::get("/avatars/me.png", async |ctx: Context| {
        ctx.response.send("route")
    });
    Route::fallback(async |ctx: Context| ctx.response.status(404).send("fallback"));

    assert_eq!(
        TestRequest::new().get("/avatars/me.png").await.text(),
        "route"
    );
    assert_eq!(
        TestRequest::new().get("/avatars/8.png").await.text(),
        "public"
    );
    assert_eq!(TestRequest::new().get("/avatars/7.png").await.text(), "png");
    assert_eq!(
        TestRequest::new().get("/avatars/9.png").await.text(),
        "fallback"
    );
}

#[tokio::test]
async fn a_disk_without_a_mount_has_no_signed_url_and_none_writes() {
    let _folders = setup().await;
    let folder = Folder::new();

    Config::set("storage.disks.local", DiskConfig::fs(&folder.0)).unwrap();

    let unmounted = Storage::disk("local")
        .unwrap()
        .get_signed_url("a.txt")
        .await
        .unwrap_err();
    let upload = Storage::disk("documents")
        .unwrap()
        .get_signed_url("a.txt")
        .method(SignedUrlMethod::Put)
        .await
        .unwrap_err();
    let private = Storage::disk("documents")
        .unwrap()
        .url("a.txt")
        .unwrap_err();

    assert!(
        matches!(unmounted, StorageError::NotSupported { .. }),
        "{unmounted}"
    );
    assert!(
        matches!(upload, StorageError::NotSupported { .. }),
        "{upload}"
    );
    assert!(
        matches!(private, StorageError::NotSupported { .. }),
        "{private}"
    );
}
