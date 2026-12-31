//! The driver `fake`, which keeps the files in memory.

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use athenna_storage::FakeDriver;
use athenna_storage::prelude::*;
use tokio::io::AsyncReadExt;

#[allow(clippy::unwrap_used)]
fn fake() -> Disk {
    Storage::disk("fake").unwrap()
}

#[tokio::test]
async fn the_disk_has_the_fake_driver() {
    assert!(fake().driver::<FakeDriver>().is_some());
}

#[tokio::test]
async fn a_file_is_written_and_read() {
    fake().put("notes.txt", "hello").await.unwrap();

    assert_eq!(fake().get("notes.txt").await.unwrap(), "hello");
    assert_eq!(fake().get_buffer("notes.txt").await.unwrap(), b"hello");
    assert!(fake().exists("notes.txt").await.unwrap());
}

#[tokio::test]
async fn a_slash_at_the_start_of_a_key_is_left_out() {
    fake().put("/users//1.txt", "hello").await.unwrap();

    assert_eq!(fake().get("users/1.txt").await.unwrap(), "hello");
    assert_eq!(fake().get("/users/1.txt").await.unwrap(), "hello");
}

#[tokio::test]
async fn a_missing_file_is_not_found() {
    let not_found = |error: StorageError| matches!(error, StorageError::NotFound { key } if key == "missing.txt");

    assert!(not_found(fake().get("missing.txt").await.unwrap_err()));
    assert!(not_found(
        fake().get_buffer("missing.txt").await.unwrap_err()
    ));
    assert!(not_found(
        fake().get_stream("missing.txt").await.unwrap_err()
    ));
    assert!(not_found(fake().stat("missing.txt").await.unwrap_err()));
    assert!(!fake().exists("missing.txt").await.unwrap());
}

#[tokio::test]
async fn the_stat_has_the_size_the_type_and_the_metadata() {
    fake()
        .put("users/1.json", "{}")
        .metadata("owner", "7")
        .await
        .unwrap();

    let stat = fake().stat("users/1.json").await.unwrap();

    assert_eq!(stat.key, "users/1.json");
    assert_eq!(stat.size, 2);
    assert_eq!(stat.content_type.as_deref(), Some("application/json"));
    assert_eq!(stat.metadata["owner"], "7");
    assert_eq!(stat.etag, None);
    assert!(stat.last_modified.is_some());
}

#[tokio::test]
async fn a_file_keeps_its_content_type() {
    fake()
        .put("report", "%PDF")
        .content_type("application/pdf")
        .await
        .unwrap();
    fake().put("blob", "x").await.unwrap();

    let report = fake().stat("report").await.unwrap();
    let blob = fake().stat("blob").await.unwrap();

    assert_eq!(report.content_type.as_deref(), Some("application/pdf"));
    assert_eq!(
        blob.content_type.as_deref(),
        Some("application/octet-stream")
    );
}

#[tokio::test]
async fn a_part_of_a_file_is_read_as_bytes() {
    fake().put("a.txt", "hello world").await.unwrap();

    assert_eq!(
        fake().get_buffer("a.txt").range(0..=4).await.unwrap(),
        b"hello"
    );
    assert_eq!(
        fake().get_buffer("a.txt").range(6..).await.unwrap(),
        b"world"
    );
    assert_eq!(fake().get_buffer("a.txt").range(20..).await.unwrap(), b"");
    assert_eq!(fake().get_buffer("a.txt").range(3..3).await.unwrap(), b"");
}

#[tokio::test]
async fn a_part_of_a_file_is_read_as_a_stream() {
    fake().put("a.txt", "hello world").await.unwrap();

    let stream = fake().get_stream("a.txt").range(6..=10).await.unwrap();

    assert_eq!(stream.bytes().await.unwrap(), b"world");
}

#[tokio::test]
async fn a_stream_is_written_with_its_progress() {
    let loaded = Arc::new(Mutex::new(Vec::new()));
    let seen = loaded.clone();

    fake()
        .put_stream("a.txt", "hello".as_bytes())
        .on_progress(move |progress| seen.lock().unwrap().push(progress.loaded))
        .await
        .unwrap();

    assert_eq!(fake().get("a.txt").await.unwrap(), "hello");
    assert_eq!(*loaded.lock().unwrap(), [5]);
}

#[tokio::test]
async fn a_copy_keeps_the_content_type_and_the_metadata() {
    fake()
        .put("a", "x")
        .content_type("image/png")
        .metadata("owner", "7")
        .await
        .unwrap();
    fake().copy("a", "b").await.unwrap();

    let copy = fake().stat("b").await.unwrap();

    assert_eq!(copy.content_type.as_deref(), Some("image/png"));
    assert_eq!(copy.metadata["owner"], "7");
    assert!(fake().exists("a").await.unwrap());
}

#[tokio::test]
async fn a_file_is_moved() {
    fake().put("a.txt", "a").await.unwrap();
    fake().put("b.txt", "b").await.unwrap();
    fake().move_to("a.txt", "b.txt").await.unwrap();

    assert!(!fake().exists("a.txt").await.unwrap());
    assert_eq!(fake().get("b.txt").await.unwrap(), "a");
    assert!(matches!(
        fake().move_to("a.txt", "c.txt").await,
        Err(StorageError::NotFound { .. })
    ));
}

#[tokio::test]
async fn a_file_is_deleted() {
    fake().put("a.txt", "a").await.unwrap();
    fake().delete("a.txt").await.unwrap();
    fake().delete("a.txt").await.unwrap();

    assert!(!fake().exists("a.txt").await.unwrap());
}

#[tokio::test]
async fn delete_all_deletes_the_files_of_a_folder() {
    for key in ["users/1.png", "users/2/a.png", "users2.png", "other.png"] {
        fake().put(key, "x").await.unwrap();
    }

    fake().delete_all("users").await.unwrap();

    let keys: Vec<String> = fake()
        .list("")
        .await
        .unwrap()
        .files
        .into_iter()
        .map(|file| file.key)
        .collect();

    assert_eq!(keys, ["other.png", "users2.png"]);

    fake().delete_all("").await.unwrap();

    assert!(fake().list("").await.unwrap().files.is_empty());
}

#[tokio::test]
async fn the_files_of_a_folder_are_listed_in_pages() {
    for key in ["users/c.png", "users/a.png", "users/b/1.png", "users2.png"] {
        fake().put(key, "x").await.unwrap();
    }

    let first = fake().list("users").limit(2).await.unwrap();
    let keys: Vec<_> = first.files.iter().map(|file| file.key.as_str()).collect();

    assert_eq!(keys, ["users/a.png", "users/b/1.png"]);
    assert_eq!(first.next_cursor.as_deref(), Some("users/b/1.png"));

    let second = fake()
        .list("users")
        .limit(2)
        .cursor(first.next_cursor.unwrap())
        .await
        .unwrap();
    let keys: Vec<_> = second.files.iter().map(|file| file.key.as_str()).collect();

    assert_eq!(keys, ["users/c.png"]);
    assert_eq!(second.next_cursor, None);
    assert_eq!(second.files[0].size, 1);
}

#[tokio::test]
async fn the_urls_are_built_and_read_back() {
    let url = fake().url("users/1 a.png").unwrap();

    assert_eq!(url, "https://fake.storage/users/1%20a.png");
    assert_eq!(fake().parse_url(&url).as_deref(), Some("users/1 a.png"));
    assert_eq!(
        fake().parse_url("users/1.png").as_deref(),
        Some("users/1.png")
    );
    assert_eq!(fake().parse_url("https://example.com/a.png"), None);
    assert_eq!(fake().parse_url(""), None);
}

#[tokio::test]
async fn the_url_of_the_disk_is_used() {
    support::disk(
        "cdn",
        DiskConfig::fake().url("https://cdn.example.com/files".into()),
    );

    let disk = Storage::disk("cdn").unwrap();

    assert_eq!(
        disk.url("a.png").unwrap(),
        "https://cdn.example.com/files/a.png"
    );
    assert_eq!(
        disk.parse_url("https://cdn.example.com/files/a.png")
            .as_deref(),
        Some("a.png")
    );
}

#[tokio::test]
async fn a_signed_url_to_read_is_predictable() {
    let signed = fake().get_signed_url("users/1.png").await.unwrap();

    assert_eq!(
        signed.url,
        "https://fake.storage/get/users/1.png?expires=300"
    );
    assert_eq!(signed.method, SignedUrlMethod::Get);
    assert_eq!(signed.key, "users/1.png");
    assert!(signed.expires_at.ends_with('Z'));
}

#[tokio::test]
async fn a_signed_url_to_write_has_its_time() {
    let signed = fake()
        .get_signed_url("users/1.png")
        .method(SignedUrlMethod::Put)
        .expires_in(Duration::from_secs(60))
        .await
        .unwrap();

    assert_eq!(
        signed.url,
        "https://fake.storage/put/users/1.png?expires=60"
    );
    assert_eq!(signed.method, SignedUrlMethod::Put);
}

#[tokio::test]
async fn each_fake_disk_has_its_own_files() {
    support::disk("s3", DiskConfig::fake());

    Storage::disk("s3")
        .unwrap()
        .put("a.txt", "s3")
        .await
        .unwrap();
    fake().put("a.txt", "fake").await.unwrap();

    assert_eq!(
        Storage::disk("s3").unwrap().get("a.txt").await.unwrap(),
        "s3"
    );
    assert_eq!(fake().get("a.txt").await.unwrap(), "fake");
}

#[tokio::test]
async fn a_fake_disk_keeps_its_files_when_the_configuration_changes() {
    support::disk("s3", DiskConfig::fake());
    Storage::disk("s3")
        .unwrap()
        .put("a.txt", "kept")
        .await
        .unwrap();
    support::disk(
        "s3",
        DiskConfig::fake().url("https://cdn.example.com".into()),
    );

    assert_eq!(
        Storage::disk("s3").unwrap().get("a.txt").await.unwrap(),
        "kept"
    );
}

#[tokio::test]
async fn a_failing_fake_disk_fails_every_action() {
    support::disk("s3", DiskConfig::fake().fail("bucket down"));

    let s3 = Storage::disk("s3").unwrap();
    let down = |error: StorageError| error.to_string() == "bucket down";

    assert!(down(s3.put("a.txt", "x").await.unwrap_err()));
    assert!(down(s3.get("a.txt").await.unwrap_err()));
    assert!(down(s3.exists("a.txt").await.unwrap_err()));
    assert!(down(s3.delete("a.txt").await.unwrap_err()));
    assert!(down(s3.list("").await.unwrap_err()));
    assert!(down(s3.get_signed_url("a.txt").await.unwrap_err()));
    assert_eq!(s3.url("a.txt").unwrap(), "https://fake.storage/a.txt");
}

#[tokio::test]
async fn a_key_that_leaves_the_disk_is_refused() {
    for key in ["../a.txt", "a/../../b", "a\\b", "a\0b", ""] {
        assert!(
            matches!(
                fake().put(key, "x").await,
                Err(StorageError::InvalidKey { .. })
            ),
            "{key:?}"
        );
    }

    let mut stream = fake().put_stream("ok.txt", "x".as_bytes());

    stream = stream.content_type("text/plain");
    stream.await.unwrap();

    let mut content = String::new();

    fake()
        .get_stream("ok.txt")
        .await
        .unwrap()
        .read_to_string(&mut content)
        .await
        .unwrap();
    assert_eq!(content, "x");
}

#[tokio::test]
async fn a_stream_of_a_file_gives_its_pieces() {
    use athenna_common::stream::StreamExt;

    let big = "a".repeat(20_000);

    fake().put("big.txt", big.clone()).await.unwrap();

    let pieces: Vec<_> = fake()
        .get_stream("big.txt")
        .await
        .unwrap()
        .map(Result::unwrap)
        .collect()
        .await;

    // Pieces of 8 KB at most, so a slow client never holds the file in memory.
    assert!(pieces.len() >= 3, "{}", pieces.len());
    assert!(pieces.iter().all(|piece| piece.len() <= 8 * 1024));
    assert_eq!(pieces.concat(), big.as_bytes());
}
