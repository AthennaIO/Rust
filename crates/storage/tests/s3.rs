//! The driver `s3`, against a small S3 on 127.0.0.1 that keeps each request.
#![cfg(feature = "s3")]

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use athenna_common::Secret;
use athenna_config::Env;
use athenna_storage::S3Driver;
use athenna_storage::prelude::*;
use support::s3::S3;
use tokio::io::AsyncReadExt;

/// The disk `s3` in the bucket `photos` of the server.
#[allow(clippy::unwrap_used)]
async fn s3() -> (Disk, S3) {
    let server = S3::start().await;

    support::disk("s3", disk(&server, "photos"));

    (Storage::disk("s3").unwrap(), server)
}

fn disk(server: &S3, bucket: &str) -> DiskConfig {
    DiskConfig::s3(bucket.into())
        .endpoint(server.url.clone())
        .path_style()
        .region("us-east-1".into())
        .credentials("AKIATEST".into(), "s3cr3t".into())
}

#[tokio::test]
async fn a_file_is_read_as_text() {
    let (disk, server) = s3().await;

    server.insert("photos", "a.txt", b"hello", "text/plain");

    assert_eq!(disk.get("a.txt").await.unwrap(), "hello");
    assert_eq!(server.last("GET").path, "/photos/a.txt");
    assert!(disk.driver::<S3Driver>().is_some());
}

#[tokio::test]
async fn a_file_is_read_as_a_stream() {
    let (disk, server) = s3().await;

    server.insert("photos", "a.txt", b"hello", "text/plain");

    let mut content = String::new();

    disk.get_stream("a.txt")
        .await
        .unwrap()
        .read_to_string(&mut content)
        .await
        .unwrap();
    assert_eq!(content, "hello");
}

#[tokio::test]
async fn a_file_is_read_as_bytes() {
    let (disk, server) = s3().await;

    server.insert("photos", "a.bin", &[0, 255, 1], "application/octet-stream");

    assert_eq!(disk.get_buffer("a.bin").await.unwrap(), [0, 255, 1]);
}

#[tokio::test]
async fn a_part_of_a_file_is_read_as_bytes() {
    let (disk, server) = s3().await;

    server.insert("photos", "a.txt", b"hello world", "text/plain");

    assert_eq!(
        disk.get_buffer("a.txt").range(0..=4).await.unwrap(),
        b"hello"
    );
    assert_eq!(server.last("GET").headers["range"], "bytes=0-4");
    assert_eq!(disk.get_buffer("a.txt").range(6..).await.unwrap(), b"world");
    assert_eq!(disk.get_buffer("a.txt").range(20..).await.unwrap(), b"");
    assert_eq!(disk.get_buffer("a.txt").range(2..2).await.unwrap(), b"");
}

#[tokio::test]
async fn a_part_of_a_file_is_read_as_a_stream() {
    let (disk, server) = s3().await;

    server.insert("photos", "a.txt", b"hello world", "text/plain");

    let stream = disk.get_stream("a.txt").range(6..=10).await.unwrap();

    assert_eq!(stream.bytes().await.unwrap(), b"world");
}

#[tokio::test]
async fn a_missing_file_is_not_found() {
    let (disk, _server) = s3().await;
    let error = disk.get_buffer("missing.txt").await.unwrap_err();

    assert_eq!(
        error,
        StorageError::NotFound {
            key: "missing.txt".into()
        }
    );
    assert!(matches!(
        disk.get_stream("missing.txt").await,
        Err(StorageError::NotFound { .. })
    ));
    assert!(matches!(
        disk.get_buffer("missing.txt").range(5..).await,
        Err(StorageError::NotFound { .. })
    ));
}

#[tokio::test]
async fn the_stat_has_the_size_the_type_and_the_metadata() {
    let (disk, server) = s3().await;

    disk.put("a.json", "{}")
        .metadata("owner", "7")
        .await
        .unwrap();

    let stat = disk.stat("a.json").await.unwrap();

    assert_eq!(server.last("HEAD").path, "/photos/a.json");
    assert_eq!(stat.size, 2);
    assert_eq!(stat.content_type.as_deref(), Some("application/json"));
    assert_eq!(stat.etag.as_deref(), Some("\"etag\""));
    assert_eq!(stat.metadata["owner"], "7");
    assert!(stat.last_modified.is_some());
}

#[tokio::test]
async fn the_stat_of_a_missing_file_is_not_found() {
    let (disk, _server) = s3().await;

    assert_eq!(
        disk.stat("missing.txt").await.unwrap_err(),
        StorageError::NotFound {
            key: "missing.txt".into()
        }
    );
}

#[tokio::test]
async fn a_file_is_written() {
    let (disk, server) = s3().await;

    disk.put("users/1.txt", "hello").await.unwrap();

    let request = server.last("PUT");

    assert_eq!(request.path, "/photos/users/1.txt");
    assert_eq!(request.headers["content-type"], "text/plain");
    assert_eq!(
        server.object("photos", "users/1.txt").unwrap().body,
        b"hello"
    );
}

#[tokio::test]
async fn a_file_without_an_extension_is_octet_stream() {
    let (disk, server) = s3().await;

    disk.put("blob", "x").await.unwrap();

    assert_eq!(
        server.last("PUT").headers["content-type"],
        "application/octet-stream"
    );
}

#[tokio::test]
async fn a_file_is_written_with_its_type_and_headers() {
    let (disk, server) = s3().await;

    disk.put("report", "%PDF")
        .content_type("application/pdf")
        .content_disposition("attachment; filename=\"report.pdf\"")
        .content_encoding("identity")
        .cache_control("max-age=60")
        .metadata("owner", "7")
        .await
        .unwrap();

    let headers = server.last("PUT").headers;

    assert_eq!(headers["content-type"], "application/pdf");
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename=\"report.pdf\""
    );
    assert_eq!(headers["content-encoding"], "identity");
    assert_eq!(headers["cache-control"], "max-age=60");
    assert_eq!(headers["x-amz-meta-owner"], "7");
}

#[tokio::test]
async fn an_acl_is_sent_signed() {
    let (disk, server) = s3().await;

    disk.put("a.png", "x").acl(Acl::PublicRead).await.unwrap();

    let request = server.last("PUT");

    assert!(request.query.contains_key("acl"));
    assert_eq!(request.headers["x-amz-acl"], "public-read");
    assert!(request.query["X-Amz-SignedHeaders"].contains("x-amz-acl"));
}

#[tokio::test]
async fn a_small_stream_is_sent_in_one_request() {
    let (disk, server) = s3().await;

    disk.put_stream("a.txt", "hello".as_bytes()).await.unwrap();

    assert_eq!(server.object("photos", "a.txt").unwrap().body, b"hello");
    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.method == "PUT")
    );
}

#[tokio::test]
async fn a_big_stream_is_sent_in_parts_with_its_progress() {
    let (disk, server) = s3().await;
    let content: Vec<u8> = (0..11 * 1024 * 1024u32)
        .map(|byte| (byte % 251) as u8)
        .collect();
    let progress = Arc::new(Mutex::new(Vec::new()));
    let seen = progress.clone();

    disk.put_stream("videos/1.mp4", std::io::Cursor::new(content.clone()))
        .metadata("owner", "7")
        .on_progress(move |progress| seen.lock().unwrap().push((progress.loaded, progress.part)))
        .await
        .unwrap();

    let object = server.object("photos", "videos/1.mp4").unwrap();
    let parts = server
        .requests()
        .iter()
        .filter(|request| request.query.contains_key("partNumber"))
        .count();
    let progress = progress.lock().unwrap();

    assert_eq!(object.body, content);
    assert_eq!(object.headers["content-type"], "video/mp4");
    assert_eq!(object.headers["x-amz-meta-owner"], "7");
    assert_eq!(parts, 3);
    assert_eq!(progress.last(), Some(&(11 * 1024 * 1024, Some(3))));
}

/// A stream that fails after more than one part.
struct Broken(usize);

impl tokio::io::AsyncRead for Broken {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
        buffer: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        if self.0 >= 6 * 1024 * 1024 {
            return std::task::Poll::Ready(Err(std::io::Error::other("the source failed")));
        }

        let size = buffer.remaining().min(64 * 1024);

        buffer.put_slice(&vec![1; size]);
        self.0 += size;
        std::task::Poll::Ready(Ok(()))
    }
}

#[tokio::test]
async fn a_failed_stream_aborts_its_upload() {
    let (disk, server) = s3().await;

    assert!(disk.put_stream("a.bin", Broken(0)).await.is_err());

    let aborted = server
        .requests()
        .iter()
        .any(|request| request.method == "DELETE" && request.query.contains_key("uploadId"));

    assert!(aborted);
    assert!(server.object("photos", "a.bin").is_none());
}

#[tokio::test]
async fn exists_asks_for_the_head_of_the_file() {
    let (disk, server) = s3().await;

    server.insert("photos", "a.txt", b"x", "text/plain");

    assert!(disk.exists("a.txt").await.unwrap());
    assert!(!disk.exists("b.txt").await.unwrap());
}

#[tokio::test]
async fn a_file_is_copied_in_s3() {
    let (disk, server) = s3().await;

    server.insert("photos", "a.png", b"x", "image/png");
    disk.copy("a.png", "b.png").await.unwrap();

    let request = server.last("PUT");

    assert_eq!(request.path, "/photos/b.png");
    assert_eq!(request.headers["x-amz-copy-source"], "photos/a.png");
    assert_eq!(
        server.object("photos", "b.png").unwrap().headers["content-type"],
        "image/png"
    );
}

#[tokio::test]
async fn a_key_with_special_characters_is_copied() {
    let (disk, server) = s3().await;
    let key = "ação/a b+c#d%e.png";

    disk.put(key, "x").await.unwrap();
    disk.copy(key, "copy/a b.png").await.unwrap();

    assert_eq!(server.object("photos", key).unwrap().body, b"x");
    assert_eq!(server.object("photos", "copy/a b.png").unwrap().body, b"x");
    assert_eq!(disk.get(key).await.unwrap(), "x");
}

#[tokio::test]
async fn a_file_is_moved_in_s3() {
    let (disk, server) = s3().await;

    server.insert("photos", "a.png", b"x", "image/png");
    disk.move_to("a.png", "b.png").await.unwrap();

    assert_eq!(server.keys("photos"), ["b.png"]);
}

#[tokio::test]
async fn a_file_is_deleted() {
    let (disk, server) = s3().await;

    server.insert("photos", "a.png", b"x", "image/png");
    disk.delete("a.png").await.unwrap();
    disk.delete("a.png").await.unwrap();

    assert!(server.keys("photos").is_empty());
}

#[tokio::test]
async fn delete_all_deletes_the_files_of_a_folder() {
    let (disk, server) = s3().await;

    for key in ["users/1.png", "users/2/a.png", "users2.png"] {
        server.insert("photos", key, b"x", "image/png");
    }

    disk.delete_all("users").await.unwrap();

    assert_eq!(server.keys("photos"), ["users2.png"]);
    assert!(
        server
            .requests()
            .iter()
            .any(|request| request.query.contains_key("delete"))
    );
}

#[tokio::test]
async fn the_files_of_a_folder_are_listed_in_pages() {
    let (disk, server) = s3().await;

    for key in ["users/c.png", "users/a.png", "users/b/1.png", "users2.png"] {
        server.insert("photos", key, b"x", "image/png");
    }

    let first = disk.list("users").limit(2).await.unwrap();
    let keys: Vec<_> = first.files.iter().map(|file| file.key.as_str()).collect();
    let request = server.last("GET");

    assert_eq!(keys, ["users/a.png", "users/b/1.png"]);
    assert_eq!(request.query["prefix"], "users/");
    assert_eq!(request.query["max-keys"], "2");

    let second = disk
        .list("users")
        .limit(2)
        .cursor(first.next_cursor.unwrap())
        .await
        .unwrap();
    let keys: Vec<_> = second.files.iter().map(|file| file.key.as_str()).collect();

    assert_eq!(keys, ["users/c.png"]);
    assert_eq!(second.next_cursor, None);
    assert_eq!(server.last("GET").query["start-after"], "users/b/1.png");
}

#[tokio::test]
async fn the_urls_have_the_bucket_in_the_host() {
    support::disk(
        "aws",
        DiskConfig::s3("photos".into()).region("sa-east-1".into()),
    );

    let disk = Storage::disk("aws").unwrap();
    let url = disk.url("users/1 a.png").unwrap();

    assert_eq!(
        url,
        "https://photos.s3.sa-east-1.amazonaws.com/users/1%20a.png"
    );
    assert_eq!(disk.parse_url(&url).as_deref(), Some("users/1 a.png"));
}

#[tokio::test]
async fn the_urls_use_the_url_of_the_disk() {
    support::disk(
        "aws",
        DiskConfig::s3("photos".into()).url("https://cdn.example.com".into()),
    );

    let disk = Storage::disk("aws").unwrap();

    assert_eq!(disk.url("a.png").unwrap(), "https://cdn.example.com/a.png");
    assert_eq!(
        disk.parse_url("https://cdn.example.com/a.png").as_deref(),
        Some("a.png")
    );
}

#[tokio::test]
async fn the_requests_are_signed_with_the_credentials_of_the_disk() {
    let (disk, server) = s3().await;

    disk.put("a.txt", "x").await.unwrap();

    let authorization = &server.last("PUT").headers["authorization"];

    assert!(authorization.starts_with("AWS4-HMAC-SHA256 Credential=AKIATEST/"));
    assert!(!authorization.contains("s3cr3t"));
}

#[tokio::test]
async fn empty_texts_written_in_the_struct_are_no_options() {
    let server = S3::start().await;

    Env::set("AWS_ACCESS_KEY_ID", "AKIAENV");
    Env::set("AWS_SECRET_ACCESS_KEY", "envsecret");
    Env::set("AWS_REGION", "sa-east-1");
    support::disk(
        "s3",
        DiskConfig {
            key: Some(Secret::new(String::new())),
            secret: Some(Secret::new(String::new())),
            region: Some(String::new()),
            url: Some(String::new()),
            ..DiskConfig::s3("photos".into())
                .endpoint(server.url.clone())
                .path_style()
        },
    );

    let disk = Storage::disk("s3").unwrap();

    disk.put("a.txt", "x").await.unwrap();

    let authorization = &server.last("PUT").headers["authorization"];

    assert!(authorization.contains("Credential=AKIAENV/"));
    assert!(authorization.contains("/sa-east-1/s3/"));
    assert_eq!(
        disk.url("a.txt").unwrap(),
        format!("{}/photos/a.txt", server.url)
    );
}

#[test]
fn an_empty_bucket_is_no_bucket() {
    support::disk(
        "s3",
        DiskConfig {
            bucket: Some(String::new()),
            ..DiskConfig::new("s3")
        },
    );

    assert!(matches!(
        Storage::disk("s3"),
        Err(StorageError::MissingOption {
            option: "bucket",
            ..
        })
    ));
}

#[tokio::test]
async fn empty_credentials_use_the_ones_of_the_environment() {
    let server = S3::start().await;

    Env::set("AWS_ACCESS_KEY_ID", "AKIAENV");
    Env::set("AWS_SECRET_ACCESS_KEY", "envsecret");
    support::disk(
        "s3",
        DiskConfig::s3("photos".into())
            .endpoint(server.url.clone())
            .path_style()
            .credentials("".into(), "".into()),
    );

    Storage::disk("s3")
        .unwrap()
        .put("a.txt", "x")
        .await
        .unwrap();

    assert!(server.last("PUT").headers["authorization"].contains("Credential=AKIAENV/"));
}

#[tokio::test]
async fn the_options_of_a_disk_change_its_bucket() {
    let (disk, server) = s3().await;
    let videos = disk
        .with_options(|config| config.bucket("videos".into()))
        .unwrap();

    videos.put("a.mp4", "x").await.unwrap();

    assert_eq!(server.keys("videos"), ["a.mp4"]);
    assert!(server.keys("photos").is_empty());
}

#[tokio::test]
async fn a_file_is_copied_from_fs_to_s3() {
    let (disk, server) = s3().await;

    support::disk("local", DiskConfig::fs(support::folder("fs-to-s3")));
    Storage::disk("local")
        .unwrap()
        .put("a.png", "x")
        .await
        .unwrap();
    Storage::disk("local")
        .unwrap()
        .copy("a.png", "b.png")
        .to_disk("s3")
        .await
        .unwrap();

    assert_eq!(
        server.object("photos", "b.png").unwrap().headers["content-type"],
        "image/png"
    );
    assert_eq!(disk.get("b.png").await.unwrap(), "x");
}

#[tokio::test]
async fn a_file_is_copied_from_s3_to_fs() {
    let (disk, server) = s3().await;

    support::disk("local", DiskConfig::fs(support::folder("s3-to-fs")));
    server.insert("photos", "a.png", b"x", "image/png");
    disk.copy("a.png", "b.png").to_disk("local").await.unwrap();

    assert_eq!(
        Storage::disk("local").unwrap().get("b.png").await.unwrap(),
        "x"
    );
    assert!(server.object("photos", "a.png").is_some());
}

#[tokio::test]
async fn a_file_is_moved_from_s3_to_fs() {
    let (disk, server) = s3().await;

    support::disk("local", DiskConfig::fs(support::folder("s3-move-fs")));
    server.insert("photos", "a.png", b"x", "image/png");
    disk.move_to("a.png", "b.png")
        .to_disk("local")
        .await
        .unwrap();

    assert_eq!(
        Storage::disk("local").unwrap().get("b.png").await.unwrap(),
        "x"
    );
    assert!(server.keys("photos").is_empty());
}

#[tokio::test]
async fn a_file_is_copied_to_another_bucket_with_its_type() {
    let (disk, server) = s3().await;

    support::disk("videos", disk_of(&server, "videos"));
    disk.put("a.png", "x").metadata("owner", "7").await.unwrap();
    disk.copy("a.png", "a.png").to_disk("videos").await.unwrap();

    let copy = server.object("videos", "a.png").unwrap();

    assert_eq!(copy.body, b"x");
    assert_eq!(copy.headers["content-type"], "image/png");
    assert_eq!(copy.headers["x-amz-meta-owner"], "7");
}

fn disk_of(server: &S3, bucket: &str) -> DiskConfig {
    disk(server, bucket)
}

#[tokio::test]
async fn a_signed_url_to_write_signs_the_content_type() {
    let (disk, server) = s3().await;
    let signed = disk
        .get_signed_url("videos/1.mp4")
        .method(SignedUrlMethod::Put)
        .content_type("video/mp4")
        .await
        .unwrap();

    assert!(
        signed
            .url
            .starts_with(&format!("{}/photos/videos/1.mp4?", server.url))
    );
    assert!(
        signed
            .url
            .contains("X-Amz-SignedHeaders=content-type%3Bhost")
    );
    assert!(signed.url.contains("X-Amz-Expires=300"));
    assert_eq!(signed.method, SignedUrlMethod::Put);
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn a_signed_url_to_read_is_created() {
    let (disk, _server) = s3().await;
    let signed = disk.get_signed_url("a.png").await.unwrap();

    assert!(signed.url.contains("X-Amz-Signature="));
    assert!(signed.url.contains("X-Amz-Credential=AKIATEST"));
    assert!(!signed.url.contains("s3cr3t"));
    assert_eq!(signed.key, "a.png");
}

#[tokio::test]
async fn a_signed_url_lasts_the_time_asked_up_to_7_days() {
    let (disk, _server) = s3().await;
    let signed = disk
        .get_signed_url("a.png")
        .expires_in(Duration::from_secs(3600))
        .await
        .unwrap();

    assert!(signed.url.contains("X-Amz-Expires=3600"));

    let error = disk
        .get_signed_url("a.png")
        .expires_in(Duration::from_secs(8 * 24 * 3600))
        .await
        .unwrap_err();

    assert_eq!(
        error,
        StorageError::ExpiresTooLate {
            seconds: 8 * 24 * 3600
        }
    );
}

#[tokio::test]
async fn a_signed_url_to_read_sets_the_headers_of_the_answer() {
    let (disk, _server) = s3().await;
    let signed = disk
        .get_signed_url("a")
        .response_content_type("application/pdf")
        .content_disposition("attachment; filename=\"a.pdf\"")
        .await
        .unwrap();

    assert!(
        signed
            .url
            .contains("response-content-type=application%2Fpdf")
    );
    assert!(
        signed
            .url
            .contains("response-content-disposition=attachment%3B%20filename%3D%22a.pdf%22")
    );
}

#[tokio::test]
async fn a_disk_without_a_bucket_fails() {
    support::disk("s3", DiskConfig::new("s3"));

    assert_eq!(
        Storage::disk("s3").unwrap_err(),
        StorageError::MissingOption {
            driver: "s3".into(),
            option: "bucket"
        }
    );
}

#[tokio::test]
async fn the_errors_of_s3_never_have_the_credentials() {
    let (disk, server) = s3().await;

    server.insert("photos", "a.txt", b"x", "text/plain");

    let error = disk.get("missing.txt").await.unwrap_err().to_string();

    assert!(!error.contains("s3cr3t"));
    assert!(!error.contains("photos"));
}
