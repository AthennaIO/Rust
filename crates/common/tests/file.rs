//! Tests of `File`. Each test works in a new folder inside the temporary folder.

use std::path::PathBuf;
use std::time::{Duration as StdDuration, UNIX_EPOCH};

use athenna_common::CommonError;
use athenna_common::prelude::*;

#[cfg(test)]
fn tmp() -> PathBuf {
    let folder = std::env::temp_dir().join(format!("athenna-{}", Str::random(12)));

    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn the_parts_of_the_path() {
    let file = File::new("/app/storage/reports/day.txt");

    assert_eq!(file.dir, PathBuf::from("/app/storage/reports"));
    assert_eq!(file.name, "day");
    assert_eq!(file.base, "day.txt");
    assert_eq!(file.extension, ".txt");
    assert_eq!(file.mime.as_deref(), Some("text/plain"));
    assert_eq!(file.href, "file:///app/storage/reports/day.txt");
    assert!(!file.file_exists);

    let file = File::new("/app/types.d.ts");

    assert_eq!(
        (file.name.as_str(), file.extension.as_str()),
        ("types.d", ".ts")
    );

    let file = File::new("/app/Makefile");

    assert_eq!(
        (file.name.as_str(), file.extension.as_str(), file.mime),
        ("Makefile", "", None)
    );
    assert_eq!(File::new("/a b/c#d.txt").href, "file:///a%20b/c%23d.txt");
}

#[test]
fn a_relative_path_starts_where_the_program_runs() {
    assert_eq!(File::new("src/../Cargo.toml").path, Path::pwd("Cargo.toml"));
    assert!(File::new("Cargo.toml").file_exists);
}

#[tokio::test]
async fn a_file_with_content_is_created_with_its_folders() {
    let tmp = tmp();
    let file = File::with_content(tmp.join("a/b/hello.txt"), "Hello!")
        .load()
        .await
        .unwrap();

    assert!(file.file_exists);
    assert_eq!(file.file_size.as_deref(), Some("6B"));
    assert_eq!(file.content.as_deref(), Some(b"Hello!".as_slice()));
    assert!(file.modified_at.is_some());
    assert_eq!(
        std::fs::read_to_string(tmp.join("a/b/hello.txt")).unwrap(),
        "Hello!"
    );

    // A file that exists keeps what it has.
    let again = File::with_content(tmp.join("a/b/hello.txt"), "Other")
        .load()
        .await
        .unwrap();

    assert_eq!(again.get_content_as_string().await.unwrap(), "Hello!");
    std::fs::remove_dir_all(tmp).unwrap();
}

#[tokio::test]
async fn a_file_without_content_must_exist() {
    let tmp = tmp();
    let error = File::new(tmp.join("nope.txt")).load().await.unwrap_err();

    assert!(matches!(error, CommonError::NotFoundFile(_)), "{error:?}");
    assert_eq!(Exception::from(error).code, "E_COMMON_NOT_FOUND_FILE");
    assert!(File::new(tmp.join("nope.txt")).load_sync().is_err());
    std::fs::remove_dir_all(tmp).unwrap();
}

#[tokio::test]
async fn the_content_is_only_read_when_asked() {
    let tmp = tmp();

    std::fs::write(tmp.join("video.mp4"), [0; 64]).unwrap();

    let file = File::new(tmp.join("video.mp4"))
        .load()
        .without_content()
        .await
        .unwrap();

    assert_eq!(file.content, None);
    assert_eq!(file.file_size.as_deref(), Some("64B"));
    assert_eq!(file.get_content().await.unwrap().len(), 64);

    let file = File::new(tmp.join("video.mp4")).load_sync().unwrap();

    assert_eq!(file.content.map(|content| content.len()), Some(64));
    std::fs::remove_dir_all(tmp).unwrap();
}

#[test]
fn a_mocked_file_has_a_random_name() {
    let file = File::with_content("/app/uploads/photo.png", "...").mocked_values();

    assert_ne!(file.name, "photo");
    assert_eq!(file.name.len(), 39);
    assert_eq!(file.extension, ".png");
    assert_eq!(file.path, PathBuf::from("/app/uploads").join(&file.base));
    assert_eq!(file.original_name, "photo");

    // A file that exists keeps its name.
    assert_eq!(File::new("Cargo.toml").mocked_values().name, "Cargo");
}

#[tokio::test]
async fn copy_move_and_remove() {
    let tmp = tmp();
    let file = File::with_content(tmp.join("a.txt"), "A")
        .load()
        .await
        .unwrap();
    let copy = file.copy(tmp.join("copies/b.txt")).await.unwrap();

    assert!(copy.is_copy && copy.file_exists);
    assert_eq!(copy.content, None);
    assert_eq!(
        std::fs::read_to_string(tmp.join("copies/b.txt")).unwrap(),
        "A"
    );

    let mut moved = copy.move_to(tmp.join("moved/c.txt")).await.unwrap();

    assert!(!tmp.join("copies/b.txt").exists());
    assert_eq!(moved.get_content_as_string().await.unwrap(), "A");

    moved.remove().await.unwrap();

    assert!(!moved.file_exists);
    assert!(!tmp.join("moved/c.txt").exists());
    assert!(matches!(
        moved.remove().await,
        Err(CommonError::NotFoundFile(_))
    ));

    // A copy onto itself would empty the file.
    let error = file.copy(&file.path).await.unwrap_err();

    assert!(
        matches!(
            error,
            CommonError::Io {
                kind: std::io::ErrorKind::InvalidInput,
                ..
            }
        ),
        "{error:?}"
    );
    assert!(file.copy_sync(tmp.join("a.txt")).is_err());
    assert_eq!(std::fs::read_to_string(tmp.join("a.txt")).unwrap(), "A");

    let copy = file.copy_sync(tmp.join("d.txt")).unwrap();
    let mut moved = copy.move_to_sync(tmp.join("e.txt")).unwrap();

    moved.remove_sync().unwrap();
    assert!(!tmp.join("d.txt").exists() && !tmp.join("e.txt").exists());
    std::fs::remove_dir_all(tmp).unwrap();
}

#[tokio::test]
async fn data_is_added_and_replaced() {
    let tmp = tmp();
    let mut file = File::with_content(tmp.join("list.csv"), "1,Ana\n")
        .load()
        .await
        .unwrap();

    file.append("2,Bia\n").await.unwrap();
    file.prepend("id,name\n").await.unwrap();

    assert_eq!(
        std::fs::read_to_string(&file.path).unwrap(),
        "id,name\n1,Ana\n2,Bia\n"
    );
    assert_eq!(
        file.get_content_as_string().await.unwrap(),
        "id,name\n1,Ana\n2,Bia\n"
    );

    file.append_sync("3,Caio\n").unwrap();
    file.prepend_sync("# people\n").unwrap();
    assert_eq!(
        file.get_content_as_string_sync().unwrap(),
        "# people\nid,name\n1,Ana\n2,Bia\n3,Caio\n"
    );

    file.set_content("new").await.unwrap();
    assert_eq!(file.get_content_as_string().await.unwrap(), "new");

    let mut other = File::new(tmp.join("other/new.txt"));

    other.set_content_sync("created").unwrap();
    assert!(other.file_exists);
    assert_eq!(
        std::fs::read_to_string(tmp.join("other/new.txt")).unwrap(),
        "created"
    );

    let mut missing = File::new(tmp.join("missing.txt"));

    assert!(matches!(
        missing.append("x").await,
        Err(CommonError::NotFoundFile(_))
    ));
    std::fs::remove_dir_all(tmp).unwrap();
}

#[tokio::test]
async fn the_content_is_read_in_formats() {
    let tmp = tmp();
    let json = File::with_content(
        tmp.join("package.json"),
        r#"{"scripts":{"test":"node --test"}}"#,
    )
    .load()
    .await
    .unwrap();
    let value: Value = json.get_content_as_json().await.unwrap();

    assert_eq!(value["scripts"]["test"], "node --test");
    assert_eq!(
        json.get_content_as_builder()
            .await
            .unwrap()
            .get("scripts.test"),
        Some(&json!("node --test"))
    );
    assert_eq!(
        json.get_content_as_builder_sync()
            .unwrap()
            .get("scripts.test"),
        Some(&json!("node --test"))
    );

    let broken = File::with_content(tmp.join("broken.json"), "{")
        .load()
        .await
        .unwrap();
    let error = broken.get_content_as_json::<Value>().await.unwrap_err();

    assert!(
        matches!(error, CommonError::InvalidData { format: "JSON", .. }),
        "{error:?}"
    );

    let binary = File::with_content(tmp.join("binary.bin"), vec![0xff, 0xfe])
        .load()
        .await
        .unwrap();

    assert!(matches!(
        binary.get_content_as_string().await,
        Err(CommonError::InvalidData {
            format: "UTF-8",
            ..
        })
    ));
    std::fs::remove_dir_all(tmp).unwrap();
}

#[cfg(feature = "yaml")]
#[tokio::test]
async fn the_content_is_read_as_yaml() {
    let tmp = tmp();
    let file = File::with_content(
        tmp.join("compose.yml"),
        "services:\n  db:\n    image: postgres\n",
    )
    .load()
    .await
    .unwrap();
    let value: Value = file.get_content_as_yaml().await.unwrap();

    assert_eq!(value["services"]["db"]["image"], "postgres");
    assert_eq!(file.get_content_as_yaml_sync::<Value>().unwrap(), value);
    std::fs::remove_dir_all(tmp).unwrap();
}

#[tokio::test]
async fn streams_read_and_write_in_parts() {
    let tmp = tmp();
    let target = File::new(tmp.join("out/copy.bin"));
    let source = File::with_content(tmp.join("source.bin"), vec![7; 100_000])
        .load()
        .await
        .unwrap();
    let mut reader = source.create_read_stream().await.unwrap();
    let mut writer = target.create_write_stream().await.unwrap();

    tokio::io::copy(&mut reader, &mut writer).await.unwrap();
    writer.flush().await.unwrap();

    let mut written = Vec::new();

    target
        .create_read_stream()
        .await
        .unwrap()
        .read_to_end(&mut written)
        .await
        .unwrap();
    assert_eq!(written, vec![7; 100_000]);
    std::fs::remove_dir_all(tmp).unwrap();
}

#[tokio::test]
async fn creates_a_file_of_the_exact_size() {
    let tmp = tmp();

    for size in [0, 1, 2, 100] {
        let path = tmp.join(format!("size-{size}.txt"));

        File::create_file_of_size(&path, size).await.unwrap();

        assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
    }

    std::fs::remove_dir_all(tmp).unwrap();
}

#[tokio::test]
async fn static_helpers() {
    let tmp = tmp();
    let path = tmp.join("sized/big.txt");

    File::create_file_of_size(&path, 100).await.unwrap();

    assert_eq!(std::fs::metadata(&path).unwrap().len(), 100);
    assert!(File::exists(&path).await && File::exists_sync(&path));
    assert!(File::is_file(&path).await.unwrap() && File::is_file_sync(&path).unwrap());
    assert!(!File::exists(&tmp).await && !File::is_file_sync(&tmp).unwrap());
    assert!(matches!(
        File::is_file(tmp.join("nope")).await,
        Err(CommonError::Io {
            kind: std::io::ErrorKind::NotFound,
            ..
        })
    ));

    File::safe_remove(&path).await.unwrap();
    File::safe_remove(&path).await.unwrap();
    assert!(!path.exists());
    std::fs::remove_dir_all(tmp).unwrap();
}

#[test]
fn json_has_the_dates_as_node_writes_them() {
    let mut file = File::new("/app/a.txt");

    file.created_at = Some(UNIX_EPOCH + StdDuration::from_millis(951_782_400_123));
    file.modified_at = Some(UNIX_EPOCH + StdDuration::from_millis(1_704_067_199_999));
    file.content = Some(b"not in the json".to_vec());

    let value = serde_json::to_value(&file).unwrap();

    assert_eq!(value["created_at"], "2000-02-29T00:00:00.123Z");
    assert_eq!(value["modified_at"], "2023-12-31T23:59:59.999Z");
    assert_eq!(value["accessed_at"], Value::Null);
    assert_eq!(value["file_exists"], false);
    assert_eq!(value["original_name"], "a");
    assert!(value.get("content").is_none());
}
