//! The driver `fs`, with the files in a folder of the machine.

mod support;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use athenna_config::Config;
use athenna_storage::FsDriver;
use athenna_storage::prelude::*;
use tokio::io::AsyncReadExt;

/// A disk `local` in a new folder, with the folder.
#[allow(clippy::unwrap_used)]
fn local(name: &str) -> (Disk, PathBuf) {
    let root = support::folder(name);

    support::disk("local", DiskConfig::fs(&root));

    (Storage::disk("local").unwrap(), root)
}

#[tokio::test]
async fn a_file_is_read_as_text() {
    let (disk, root) = local("text");

    std::fs::write(root.join("a.txt"), "hello").unwrap();

    assert_eq!(disk.get("a.txt").await.unwrap(), "hello");
    assert!(disk.driver::<FsDriver>().is_some());
}

#[tokio::test]
async fn a_file_is_read_as_a_stream() {
    let (disk, root) = local("stream");

    std::fs::write(root.join("a.txt"), "hello").unwrap();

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
    let (disk, root) = local("bytes");

    std::fs::write(root.join("a.bin"), [0, 255, 1]).unwrap();

    assert_eq!(disk.get_buffer("a.bin").await.unwrap(), [0, 255, 1]);
}

#[tokio::test]
async fn a_part_of_a_file_is_read_as_bytes() {
    let (disk, root) = local("range-bytes");

    std::fs::write(root.join("a.txt"), "hello world").unwrap();

    assert_eq!(
        disk.get_buffer("a.txt").range(0..=4).await.unwrap(),
        b"hello"
    );
    assert_eq!(disk.get_buffer("a.txt").range(6..).await.unwrap(), b"world");
    assert_eq!(disk.get_buffer("a.txt").range(20..).await.unwrap(), b"");
    assert_eq!(disk.get_buffer("a.txt").range(4..4).await.unwrap(), b"");
}

#[tokio::test]
async fn a_part_of_a_file_is_read_as_a_stream() {
    let (disk, root) = local("range-stream");

    std::fs::write(root.join("a.txt"), "hello world").unwrap();

    let stream = disk.get_stream("a.txt").range(6..=10).await.unwrap();

    assert_eq!(stream.bytes().await.unwrap(), b"world");
}

#[tokio::test]
async fn a_missing_file_or_a_folder_is_not_found() {
    let (disk, root) = local("missing");

    std::fs::create_dir_all(root.join("folder")).unwrap();

    for key in ["missing.txt", "folder", "folder/missing.txt"] {
        let not_found = |error: StorageError| matches!(error, StorageError::NotFound { .. });

        assert!(not_found(disk.get_buffer(key).await.unwrap_err()), "{key}");
        assert!(not_found(disk.get_stream(key).await.unwrap_err()), "{key}");
        assert!(not_found(disk.stat(key).await.unwrap_err()), "{key}");
        assert!(!disk.exists(key).await.unwrap(), "{key}");
    }
}

#[tokio::test]
async fn the_error_of_a_missing_file_never_has_the_folder_of_the_server() {
    let (disk, root) = local("no-root");
    let error = disk.get("missing.txt").await.unwrap_err().to_string();

    assert_eq!(error, r#"the file "missing.txt" does not exist"#);
    assert!(!error.contains(&root.display().to_string()));
}

#[tokio::test]
async fn the_stat_has_the_size_the_type_and_the_date() {
    let (disk, root) = local("stat");

    std::fs::write(root.join("a.json"), "{}").unwrap();

    let stat = disk.stat("a.json").await.unwrap();

    assert_eq!(stat.key, "a.json");
    assert_eq!(stat.size, 2);
    assert_eq!(stat.content_type.as_deref(), Some("application/json"));
    assert_eq!(stat.etag, None);
    assert!(stat.metadata.is_empty());
    assert!(stat.last_modified.is_some());
}

#[tokio::test]
async fn the_stat_has_no_type_for_an_unknown_extension() {
    let (disk, root) = local("stat-unknown");

    std::fs::write(root.join("a.unknown-ext"), "x").unwrap();

    assert_eq!(disk.stat("a.unknown-ext").await.unwrap().content_type, None);
}

#[tokio::test]
async fn a_file_is_written_with_its_folders() {
    let (disk, root) = local("put");

    disk.put("users/1/a.txt", "hello").await.unwrap();

    assert_eq!(
        std::fs::read_to_string(root.join("users/1/a.txt")).unwrap(),
        "hello"
    );
}

#[tokio::test]
async fn a_file_replaces_the_one_with_its_key() {
    let (disk, root) = local("replace");

    disk.put("a.txt", "a longer text").await.unwrap();
    disk.put("a.txt", "short").await.unwrap();

    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "short"
    );
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
}

#[tokio::test]
async fn the_options_that_a_folder_cannot_keep_are_left_out() {
    let (disk, _) = local("options");

    disk.put("a.txt", "x")
        .content_type("image/png")
        .cache_control("max-age=60")
        .metadata("owner", "7")
        .acl(Acl::PublicRead)
        .await
        .unwrap();

    assert_eq!(disk.get("a.txt").await.unwrap(), "x");
}

#[tokio::test]
async fn a_stream_is_written() {
    let (disk, root) = local("put-stream");
    let source = root.join("source.bin");
    let content: Vec<u8> = (0..200_000u32).map(|byte| (byte % 251) as u8).collect();

    std::fs::write(&source, &content).unwrap();

    let file = tokio::fs::File::open(&source).await.unwrap();

    disk.put_stream("videos/1.bin", file).await.unwrap();

    assert_eq!(std::fs::read(root.join("videos/1.bin")).unwrap(), content);
}

#[tokio::test]
async fn a_stream_reports_its_progress() {
    let (disk, _) = local("progress");
    let content = vec![7; 150_000];
    let loaded = Arc::new(Mutex::new(Vec::new()));
    let seen = loaded.clone();

    disk.put_stream("a.bin", std::io::Cursor::new(content))
        .on_progress(move |progress| seen.lock().unwrap().push(progress.loaded))
        .await
        .unwrap();

    let loaded = loaded.lock().unwrap();

    assert!(loaded.len() > 1);
    assert_eq!(loaded.last(), Some(&150_000));
}

/// A stream that fails after some bytes.
struct Broken(bool);

impl tokio::io::AsyncRead for Broken {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
        buffer: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        if self.0 {
            return std::task::Poll::Ready(Err(std::io::Error::other("the source failed")));
        }

        self.0 = true;
        buffer.put_slice(b"half");
        std::task::Poll::Ready(Ok(()))
    }
}

#[tokio::test]
async fn a_failed_stream_keeps_the_file_that_was_there() {
    let (disk, root) = local("broken");

    disk.put("a.txt", "old").await.unwrap();

    assert!(disk.put_stream("a.txt", Broken(false)).await.is_err());
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "old");
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
}

#[tokio::test]
async fn exists_finds_only_files() {
    let (disk, _) = local("exists");

    disk.put("a.txt", "x").await.unwrap();

    assert!(disk.exists("a.txt").await.unwrap());
    assert!(!disk.exists("b.txt").await.unwrap());
}

#[tokio::test]
async fn a_file_is_copied() {
    let (disk, root) = local("copy");

    disk.put("a.txt", "a").await.unwrap();
    disk.put("b.txt", "b").await.unwrap();
    disk.copy("a.txt", "b.txt").await.unwrap();
    disk.copy("a.txt", "copies/c.txt").await.unwrap();

    assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "a");
    assert_eq!(
        std::fs::read_to_string(root.join("copies/c.txt")).unwrap(),
        "a"
    );
    assert!(disk.exists("a.txt").await.unwrap());
}

#[tokio::test]
async fn a_file_is_moved_over_the_one_there() {
    let (disk, root) = local("move");

    disk.put("a.txt", "a").await.unwrap();
    disk.put("b.txt", "b").await.unwrap();
    disk.move_to("a.txt", "b.txt").await.unwrap();

    assert!(!root.join("a.txt").exists());
    assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "a");

    disk.move_to("b.txt", "b.txt").await.unwrap();

    assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "a");
}

#[tokio::test]
async fn a_file_is_deleted() {
    let (disk, root) = local("delete");

    disk.put("a.txt", "a").await.unwrap();
    disk.delete("a.txt").await.unwrap();
    disk.delete("a.txt").await.unwrap();

    assert!(!root.join("a.txt").exists());
}

#[tokio::test]
async fn delete_all_deletes_the_files_of_a_folder() {
    let (disk, root) = local("delete-all");

    for key in ["users/1.png", "users/2/a.png", "users2.png"] {
        disk.put(key, "x").await.unwrap();
    }

    disk.delete_all("users").await.unwrap();

    assert!(!root.join("users").exists());
    assert!(root.join("users2.png").exists());

    disk.delete_all("").await.unwrap();

    assert!(root.exists());
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
}

#[tokio::test]
async fn the_files_of_a_folder_are_listed_in_pages() {
    let (disk, root) = local("list");

    for key in ["users/c.png", "users/a.png", "users/b/1.png", "users2.png"] {
        disk.put(key, "x").await.unwrap();
    }

    std::fs::write(root.join("users/.a.png.1-1.athenna-tmp"), "half").unwrap();

    let first = disk.list("users").limit(2).await.unwrap();
    let keys: Vec<_> = first.files.iter().map(|file| file.key.as_str()).collect();

    assert_eq!(keys, ["users/a.png", "users/b/1.png"]);

    let second = disk
        .list("users")
        .limit(2)
        .cursor(first.next_cursor.unwrap())
        .await
        .unwrap();
    let keys: Vec<_> = second.files.iter().map(|file| file.key.as_str()).collect();

    assert_eq!(keys, ["users/c.png"]);
    assert_eq!(second.next_cursor, None);
    assert_eq!(second.files[0].size, 1);
    assert_eq!(disk.list("").await.unwrap().files.len(), 4);
}

#[tokio::test]
async fn a_root_that_does_not_exist_has_no_files() {
    let root = support::folder("no-folder").join("missing");

    support::disk("local", DiskConfig::fs(&root));

    let disk = Storage::disk("local").unwrap();

    assert!(disk.list("").await.unwrap().files.is_empty());
    assert!(!disk.exists("a.txt").await.unwrap());
    disk.delete("a.txt").await.unwrap();
    disk.delete_all("").await.unwrap();
}

#[tokio::test]
async fn url_needs_the_url_of_the_disk() {
    let (disk, _) = local("no-url");

    assert_eq!(
        disk.url("a.png").unwrap_err(),
        StorageError::NotSupported {
            driver: "fs".into(),
            method: "url"
        }
    );
    assert_eq!(disk.parse_url("https://example.com/a.png"), None);
    assert_eq!(
        disk.parse_url("/users/a.png").as_deref(),
        Some("users/a.png")
    );
}

#[tokio::test]
async fn the_urls_are_built_and_read_back() {
    let root = support::folder("url");

    support::disk(
        "local",
        DiskConfig::fs(&root).url("https://example.com/files".into()),
    );

    let disk = Storage::disk("local").unwrap();
    let url = disk.url("users/1 a.png").unwrap();

    assert_eq!(url, "https://example.com/files/users/1%20a.png");
    assert_eq!(disk.parse_url(&url).as_deref(), Some("users/1 a.png"));
    assert_eq!(
        disk.parse_url("https://other.example.com/files/a.png"),
        None
    );
}

#[tokio::test]
async fn fs_signs_urls_only_with_a_mount() {
    let (disk, _) = local("signed");
    let error = disk
        .get_signed_url("a.png")
        .expires_in(Duration::from_secs(60))
        .await
        .unwrap_err();

    assert_eq!(
        error,
        StorageError::NotSupported {
            driver: "fs".into(),
            method: "get_signed_url without a mount"
        }
    );

    let root = support::folder("signed-mount");

    athenna_config::Env::set(
        "APP_KEY",
        "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=",
    );
    Config::set("app.url", "https://example.com/").unwrap();
    support::disk("documents", DiskConfig::fs(&root).mount("documents/"));

    let disk = Storage::disk("documents").unwrap();
    let signed = disk.get_signed_url("reports/1 a.pdf").await.unwrap();

    assert!(
        signed
            .url
            .starts_with("https://example.com/documents/reports/1%20a.pdf?expires="),
        "{}",
        signed.url
    );
    assert!(signed.url.contains("&signature="), "{}", signed.url);
    assert_eq!(signed.method, SignedUrlMethod::Get);
    assert_eq!(signed.key, "reports/1 a.pdf");

    // Only to read, as a write would need a route of the application.
    assert_eq!(
        disk.get_signed_url("a.pdf")
            .method(SignedUrlMethod::Put)
            .await
            .unwrap_err(),
        StorageError::NotSupported {
            driver: "fs".into(),
            method: "get_signed_url with PUT"
        }
    );
    assert!(matches!(
        disk.get_signed_url("a.pdf").expires_in(Duration::MAX).await,
        Err(StorageError::Sign { .. })
    ));

    athenna_config::Env::set("APP_KEY", "");
    Config::clear();
    support::disk("documents", DiskConfig::fs(&root).mount("/documents"));

    assert!(matches!(
        Storage::disk("documents")
            .unwrap()
            .get_signed_url("a.pdf")
            .await,
        Err(StorageError::Sign { .. })
    ));
}

#[tokio::test]
async fn a_public_mount_gives_the_url_of_its_files() {
    let root = support::folder("public-mount");

    Config::set("app.url", "https://example.com").unwrap();
    support::disk("avatars", DiskConfig::fs(&root).mount("/avatars").public());
    support::disk("documents", DiskConfig::fs(&root).mount("/documents"));

    assert_eq!(
        Storage::disk("avatars")
            .unwrap()
            .url("users/1 a.png")
            .unwrap(),
        "https://example.com/avatars/users/1%20a.png"
    );
    // A private one, only with a signed URL.
    assert!(Storage::disk("documents").unwrap().url("a.png").is_err());
}

#[tokio::test]
async fn a_key_never_leaves_the_root() {
    let (disk, root) = local("traversal");
    let outside = root
        .parent()
        .unwrap()
        .join(format!("outside-{}.txt", std::process::id()));

    std::fs::write(&outside, "secret").unwrap();

    let name = outside.file_name().unwrap().to_str().unwrap();
    let escape = format!("../{name}");

    assert!(matches!(
        disk.get(&escape).await,
        Err(StorageError::InvalidKey { .. })
    ));
    assert!(matches!(
        disk.put(&escape, "x").await,
        Err(StorageError::InvalidKey { .. })
    ));
    assert!(matches!(
        disk.delete(&escape).await,
        Err(StorageError::InvalidKey { .. })
    ));
    assert!(matches!(
        disk.delete_all("..").await,
        Err(StorageError::InvalidKey { .. })
    ));
    assert!(matches!(
        disk.list("../..").await,
        Err(StorageError::InvalidKey { .. })
    ));
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "secret");

    disk.put(&format!("/{name}"), "inside").await.unwrap();

    assert_eq!(std::fs::read_to_string(root.join(name)).unwrap(), "inside");
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "secret");

    std::fs::remove_file(outside).unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_never_leaves_the_root() {
    let (disk, root) = local("links");
    let outside = support::folder("links-outside");

    std::fs::write(outside.join("secret.txt"), "secret").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("out")).unwrap();
    std::os::unix::fs::symlink(outside.join("secret.txt"), root.join("secret.txt")).unwrap();

    let refused =
        |result: Result<(), StorageError>| matches!(result, Err(StorageError::InvalidKey { .. }));

    assert!(refused(disk.get("out/secret.txt").await.map(|_| ())));
    assert!(refused(disk.get("secret.txt").await.map(|_| ())));
    assert!(refused(disk.put("out/new.txt", "x").await));
    assert!(refused(disk.put("out/a/b/new.txt", "x").await));
    assert!(refused(disk.delete("out/secret.txt").await));
    disk.delete_all("out").await.unwrap();
    assert!(refused(disk.copy("secret.txt", "copy.txt").await));
    assert!(refused(disk.list("out").await.map(|_| ())));

    assert!(!outside.join("new.txt").exists());
    assert!(!outside.join("a").exists());
    assert_eq!(
        std::fs::read_to_string(outside.join("secret.txt")).unwrap(),
        "secret"
    );

    let keys: Vec<String> = disk
        .list("")
        .await
        .unwrap()
        .files
        .into_iter()
        .map(|file| file.key)
        .collect();

    assert!(keys.is_empty(), "{keys:?}");

    std::fs::write(root.join("inside.txt"), "inside").unwrap();
    std::os::unix::fs::symlink(root.join("inside.txt"), root.join("alias.txt")).unwrap();

    assert_eq!(disk.get("alias.txt").await.unwrap(), "inside");
}
