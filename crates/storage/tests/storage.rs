//! The disks together: the default one, copies between disks and downloads.

mod support;

use athenna_config::Config;
use athenna_storage::prelude::*;

#[allow(clippy::unwrap_used)]
fn fake() -> Disk {
    Storage::disk("fake").unwrap()
}

#[tokio::test]
async fn the_options_of_a_disk_never_change_the_disk_itself() {
    let cdn = fake()
        .with_options(|config| config.url("https://cdn.example.com".into()))
        .unwrap();

    assert_eq!(cdn.url("a.png").unwrap(), "https://cdn.example.com/a.png");
    assert_eq!(fake().url("a.png").unwrap(), "https://fake.storage/a.png");
    assert_eq!(cdn.name(), "fake");
}

#[tokio::test]
async fn the_functions_of_storage_use_the_default_disk() {
    Config::set("storage.default", "fake").unwrap();

    Storage::put("a.txt", "hello").await.unwrap();

    assert_eq!(fake().get("a.txt").await.unwrap(), "hello");
    assert_eq!(Storage::get("a.txt").await.unwrap(), "hello");
    assert!(Storage::exists("a.txt").await.unwrap());
    assert_eq!(Storage::url("a.txt").unwrap(), "https://fake.storage/a.txt");
    assert_eq!(
        Storage::parse_url("https://fake.storage/a.txt").as_deref(),
        Some("a.txt")
    );

    Storage::delete("a.txt").await.unwrap();

    assert!(!Storage::exists("a.txt").await.unwrap());
}

#[tokio::test]
async fn a_default_disk_that_does_not_exist_fails_when_awaited() {
    Config::set("storage.default", "missing").unwrap();

    assert!(matches!(
        Storage::put("a.txt", "x").await,
        Err(StorageError::NotConfigured { .. })
    ));
    assert_eq!(Storage::parse_url("a.txt"), None);
}

#[tokio::test]
async fn a_file_is_copied_to_another_disk() {
    support::disk("local", DiskConfig::fs(support::folder("copy-across")));

    fake().put("a.txt", "hello").await.unwrap();
    fake()
        .copy("a.txt", "b.txt")
        .to_disk("local")
        .await
        .unwrap();

    let local = Storage::disk("local").unwrap();

    assert_eq!(local.get("b.txt").await.unwrap(), "hello");
    assert!(fake().exists("a.txt").await.unwrap());
}

#[tokio::test]
async fn a_copy_to_another_disk_keeps_the_type_and_the_metadata() {
    support::disk("backup", DiskConfig::fake());

    fake()
        .put("report", "%PDF")
        .content_type("application/pdf")
        .metadata("owner", "7")
        .await
        .unwrap();
    fake()
        .copy("report", "report")
        .to_disk("backup")
        .await
        .unwrap();

    let stat = Storage::disk("backup")
        .unwrap()
        .stat("report")
        .await
        .unwrap();

    assert_eq!(stat.content_type.as_deref(), Some("application/pdf"));
    assert_eq!(stat.metadata["owner"], "7");
}

#[tokio::test]
async fn a_file_is_moved_to_another_disk() {
    support::disk("local", DiskConfig::fs(support::folder("move-across")));

    fake().put("a.txt", "hello").await.unwrap();
    fake()
        .move_to("a.txt", "b.txt")
        .to_disk("local")
        .await
        .unwrap();

    assert_eq!(
        Storage::disk("local").unwrap().get("b.txt").await.unwrap(),
        "hello"
    );
    assert!(!fake().exists("a.txt").await.unwrap());
}

#[tokio::test]
async fn a_copy_to_the_same_disk_stays_in_it() {
    fake().put("a.txt", "hello").await.unwrap();
    fake().copy("a.txt", "b.txt").to_disk("fake").await.unwrap();

    assert_eq!(fake().get("b.txt").await.unwrap(), "hello");
}

#[tokio::test]
async fn a_copy_to_a_disk_that_does_not_exist_fails() {
    fake().put("a.txt", "hello").await.unwrap();

    assert!(matches!(
        fake().copy("a.txt", "b.txt").to_disk("missing").await,
        Err(StorageError::NotConfigured { .. })
    ));
}

#[tokio::test]
async fn a_url_is_downloaded_into_a_file() {
    let url = support::serve(200, "image/png; charset=binary", &[1, 2, 3]).await;

    fake()
        .put_from_url("a", format!("{url}/a.png"))
        .await
        .unwrap();

    assert_eq!(fake().get_buffer("a").await.unwrap(), [1, 2, 3]);
    assert_eq!(
        fake().stat("a").await.unwrap().content_type.as_deref(),
        Some("image/png")
    );
}

#[tokio::test]
async fn the_content_type_given_wins_over_the_one_of_the_url() {
    let url = support::serve(200, "image/png", &[1]).await;

    fake()
        .put_from_url("a", url)
        .content_type("image/webp")
        .await
        .unwrap();

    assert_eq!(
        fake().stat("a").await.unwrap().content_type.as_deref(),
        Some("image/webp")
    );
}

#[tokio::test]
async fn a_url_that_answers_an_error_is_not_downloaded() {
    let url = support::serve(404, "text/plain", b"not found").await;
    let error = fake().put_from_url("a", url).await.unwrap_err();

    assert_eq!(
        error,
        StorageError::Download {
            reason: "the server answered 404".into()
        }
    );
    assert!(!fake().exists("a").await.unwrap());
}

#[tokio::test]
async fn a_url_that_cannot_be_reached_is_not_downloaded() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/a.png?X-Amz-Signature=secret-signature",
        listener.local_addr().unwrap()
    );

    drop(listener);

    let error = fake().put_from_url("a", url).await.unwrap_err();

    assert!(matches!(error, StorageError::Download { .. }));
    assert!(!format!("{error} {error:?}").contains("secret-signature"));
}

#[tokio::test]
async fn a_disk_is_bound_to_its_name() {
    support::disk("photos", DiskConfig::fake());

    let photos = Storage::disk("photos").unwrap();

    photos.put("a.txt", "photos").await.unwrap();

    assert_eq!(photos.name(), "photos");
    assert!(!fake().exists("a.txt").await.unwrap());
}
