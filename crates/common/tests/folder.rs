//! Tests of `Folder`. Each test works in a new folder inside the temporary folder.

use std::path::PathBuf;

use athenna_common::CommonError;
use athenna_common::prelude::*;

/// A new folder with `a.txt`, `b.json`, `models/user.rs`, `models/post.rs` and
/// `models/old/legacy.rs`.
#[cfg(test)]
fn tree() -> PathBuf {
    let folder = std::env::temp_dir().join(format!("athenna-{}", Str::random(12)));

    std::fs::create_dir_all(folder.join("models/old")).unwrap();
    std::fs::write(folder.join("a.txt"), "aaaa").unwrap();
    std::fs::write(folder.join("b.json"), "{}").unwrap();
    std::fs::write(folder.join("models/user.rs"), "user").unwrap();
    std::fs::write(folder.join("models/post.rs"), "post").unwrap();
    std::fs::write(folder.join("models/old/legacy.rs"), "legacy").unwrap();
    folder
}

#[cfg(test)]
fn names(files: &[File]) -> Vec<String> {
    let mut names: Vec<String> = files.iter().map(|file| file.base.clone()).collect();

    names.sort();
    names
}

#[tokio::test]
async fn a_folder_is_loaded_with_its_files_and_folders() {
    let tree = tree();
    let folder = Folder::new(&tree).load().await.unwrap();

    assert_eq!(names(&folder.files), ["a.txt", "b.json"]);
    assert_eq!(folder.folders.len(), 1);
    assert_eq!(folder.folders[0].name, "models");
    assert_eq!(names(&folder.folders[0].files), ["post.rs", "user.rs"]);
    assert_eq!(folder.folders[0].folders[0].name, "old");
    assert_eq!(folder.files[0].content, None);
    assert_eq!(folder.folder_size.as_deref(), Some("20B"));
    assert_eq!(folder.folders[0].folder_size.as_deref(), Some("14B"));
    assert!(folder.created_at.is_some() || cfg!(target_os = "linux"));

    let sync = Folder::new(&tree).load_sync().unwrap();

    assert_eq!(sync.folder_size, folder.folder_size);
    assert_eq!(Folder::folder_size(&tree).await.unwrap(), 20);
    assert_eq!(Folder::folder_size_sync(&tree).unwrap(), 20);
    std::fs::remove_dir_all(tree).unwrap();
}

#[tokio::test]
async fn the_options_choose_what_is_read() {
    let tree = tree();
    let folder = Folder::new(&tree).load().without_sub().await.unwrap();

    assert!(folder.folders.is_empty());
    assert_eq!(folder.files.len(), 2);
    assert!(folder.files.iter().all(|file| file.content.is_none()));

    let folder = Folder::new(&tree).load().with_content().sync().unwrap();

    assert_eq!(folder.files[0].content.as_deref(), Some(b"aaaa".as_slice()));
    assert!(!folder.folders.is_empty());
    assert!(folder.folders[0].files[0].content.is_some());

    let folder = Folder::new(&tree)
        .load()
        .without_sub()
        .with_content()
        .sync()
        .unwrap();

    assert!(folder.folders.is_empty());
    assert!(folder.files[0].content.is_some());
    std::fs::remove_dir_all(tree).unwrap();
}

#[tokio::test]
async fn a_folder_that_does_not_exist_is_created() {
    let tree = tree();
    let folder = Folder::new(tree.join("new/inner")).load().await.unwrap();

    assert!(folder.folder_exists);
    assert!(tree.join("new/inner").is_dir());
    assert_eq!(folder.folder_size.as_deref(), Some("0B"));
    std::fs::remove_dir_all(tree).unwrap();
}

#[tokio::test]
async fn files_are_found_by_a_pattern() {
    let tree = tree();
    let folder = Folder::new(&tree);

    assert_eq!(
        names(&folder.get_files_by_pattern("**/*.rs").await.unwrap()),
        ["legacy.rs", "post.rs", "user.rs"]
    );
    assert_eq!(
        names(&folder.get_files_by_pattern("models/*.rs").await.unwrap()),
        ["post.rs", "user.rs"]
    );
    assert_eq!(
        names(&folder.get_files_by_pattern("*").await.unwrap()),
        ["a.txt", "b.json"]
    );
    assert_eq!(
        names(
            &folder
                .get_files_by_pattern("**/*.{txt,json}")
                .await
                .unwrap()
        ),
        ["a.txt", "b.json"]
    );
    assert_eq!(folder.get_files_by_pattern_sync("**/*").unwrap().len(), 5);

    let error = folder.get_files_by_pattern("**/[.rs").await.unwrap_err();

    assert_eq!(error, CommonError::InvalidPattern("**/[.rs".to_string()));
    assert_eq!(Exception::from(error).code, "E_COMMON_INVALID_PATTERN");
    std::fs::remove_dir_all(tree).unwrap();
}

#[tokio::test]
async fn folders_are_found_by_a_pattern() {
    let tree = tree();
    let folder = Folder::new(&tree);
    let all: Vec<String> = folder
        .get_folders_by_pattern("**")
        .await
        .unwrap()
        .into_iter()
        .map(|folder| folder.name)
        .collect();
    let old: Vec<String> = folder
        .get_folders_by_pattern_sync("**/old")
        .unwrap()
        .into_iter()
        .map(|folder| folder.name)
        .collect();
    let top: Vec<String> = folder
        .get_folders_by_pattern("*")
        .await
        .unwrap()
        .into_iter()
        .map(|folder| folder.name)
        .collect();

    assert_eq!(all, ["models", "old"]);
    assert_eq!(old, ["old"]);
    assert_eq!(top, ["models"]);
    std::fs::remove_dir_all(tree).unwrap();
}

/// The case of the test of Node.js, with an empty folder too.
#[tokio::test]
async fn the_size_is_of_the_files_of_every_folder_inside() {
    let tree = tree();

    std::fs::create_dir(tree.join("empty")).unwrap();

    assert_eq!(Folder::folder_size(&tree).await.unwrap(), 20);
    assert_eq!(Folder::folder_size_sync(&tree).unwrap(), 20);
    assert_eq!(
        Folder::new(&tree)
            .load()
            .await
            .unwrap()
            .folder_size
            .as_deref(),
        Some("20B")
    );
    assert_eq!(
        Folder::new(&tree)
            .load_sync()
            .unwrap()
            .folder_size
            .as_deref(),
        Some("20B")
    );
    std::fs::remove_dir_all(tree).unwrap();
}

#[tokio::test]
async fn only_the_folders_that_match_the_pattern_are_found() {
    let tree = tree();

    std::fs::create_dir_all(tree.join("old")).unwrap();
    std::fs::create_dir_all(tree.join("models/new")).unwrap();

    let folder = Folder::new(&tree);
    let paths = |pattern: &str| {
        let mut paths: Vec<PathBuf> = folder
            .get_folders_by_pattern_sync(pattern)
            .unwrap()
            .into_iter()
            .map(|folder| folder.path)
            .collect();

        paths.sort();
        paths
    };

    assert_eq!(paths("**/old"), [tree.join("models/old"), tree.join("old")]);
    assert_eq!(paths("old"), [tree.join("old")]);
    assert!(paths("none").is_empty());
    std::fs::remove_dir_all(tree).unwrap();
}

#[tokio::test]
async fn copy_move_and_remove() {
    let tree = tree();
    let parent = tree
        .parent()
        .unwrap()
        .join(format!("athenna-{}", Str::random(12)));
    let folder = Folder::new(tree.join("models")).load().await.unwrap();
    let copy = folder.copy(parent.join("copy")).await.unwrap();

    assert!(copy.is_copy);
    assert_eq!(copy.folder_size.as_deref(), Some("14B"));
    assert_eq!(
        std::fs::read_to_string(parent.join("copy/old/legacy.rs")).unwrap(),
        "legacy"
    );

    let mut moved = copy.move_to(parent.join("moved")).await.unwrap();

    assert!(!parent.join("copy").exists());
    assert_eq!(
        std::fs::read_to_string(parent.join("moved/user.rs")).unwrap(),
        "user"
    );

    moved.remove().await.unwrap();
    assert!(!parent.join("moved").exists() && !moved.folder_exists);
    assert!(matches!(
        moved.remove().await,
        Err(CommonError::NotFoundFolder(_))
    ));

    let copy = folder.copy_sync(parent.join("sync")).unwrap();
    let mut moved = copy.move_to_sync(parent.join("sync-moved")).unwrap();

    moved.remove_sync().unwrap();
    assert!(!parent.join("sync-moved").exists());
    std::fs::remove_dir_all(tree).unwrap();
    std::fs::remove_dir_all(parent).unwrap();
}

#[tokio::test]
async fn a_folder_cannot_go_inside_itself() {
    let tree = tree();
    let folder = Folder::new(tree.join("models")).load().await.unwrap();
    let error = folder
        .copy(tree.join("models/old/again"))
        .await
        .unwrap_err();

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
    assert!(
        folder
            .clone()
            .move_to_sync(tree.join("models/inner"))
            .is_err()
    );
    assert!(!tree.join("models/old/again").exists());
    std::fs::remove_dir_all(tree).unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn a_loop_of_links_does_not_hang() {
    let tree = tree();

    std::os::unix::fs::symlink(&tree, tree.join("models/back")).unwrap();
    std::os::unix::fs::symlink(tree.join("a.txt"), tree.join("link.txt")).unwrap();
    std::os::unix::fs::symlink(tree.join("gone.txt"), tree.join("models/broken.txt")).unwrap();

    let folder = Folder::new(&tree).load().await.unwrap();

    assert_eq!(names(&folder.files), ["a.txt", "b.json", "link.txt"]);
    assert_eq!(names(&folder.folders[0].files), ["post.rs", "user.rs"]);
    // The size of a link is of another place, so it is not counted.
    assert_eq!(folder.folder_size.as_deref(), Some("20B"));
    assert_eq!(Folder::folder_size(&tree).await.unwrap(), 20);
    assert_eq!(Folder::folder_size_sync(&tree).unwrap(), 20);
    assert_eq!(
        Folder::new(&tree)
            .load_sync()
            .unwrap()
            .folder_size
            .as_deref(),
        Some("20B")
    );
    assert_eq!(
        folder.get_files_by_pattern_sync("**/*.rs").unwrap().len(),
        3
    );

    let copy = Folder::new(tree.join("models"))
        .copy(
            tree.parent()
                .unwrap()
                .join(format!("athenna-{}", Str::random(12))),
        )
        .await
        .unwrap();

    assert!(!copy.path.join("back").exists());
    std::fs::remove_dir_all(&copy.path).unwrap();
    std::fs::remove_dir_all(tree).unwrap();
}

#[tokio::test]
async fn a_folder_is_not_moved_over_another_with_files() {
    let tree = tree();

    std::fs::create_dir_all(tree.join("other")).unwrap();
    std::fs::write(tree.join("other/keep.txt"), "keep").unwrap();

    let error = Folder::new(tree.join("models"))
        .move_to(tree.join("other"))
        .await
        .unwrap_err();

    assert!(matches!(error, CommonError::Io { .. }), "{error:?}");
    assert!(
        tree.join("models/user.rs").exists(),
        "the folder was removed"
    );
    assert!(
        !tree.join("other/user.rs").exists(),
        "the folders were mixed"
    );
    assert!(
        Folder::new(tree.join("models"))
            .move_to_sync(tree.join("other"))
            .is_err()
    );
    std::fs::remove_dir_all(tree).unwrap();
}

#[tokio::test]
async fn static_helpers() {
    let tree = tree();

    assert!(Folder::exists(&tree).await && Folder::exists_sync(&tree));
    assert!(!Folder::exists(tree.join("a.txt")).await);
    assert!(
        Folder::is_folder(&tree).await.unwrap()
            && !Folder::is_folder_sync(tree.join("a.txt")).unwrap()
    );
    assert!(Folder::is_folder(tree.join("nope")).await.is_err());

    Folder::safe_remove(tree.join("models")).await.unwrap();
    Folder::safe_remove(tree.join("models")).await.unwrap();
    Folder::safe_remove_sync(tree.join("models")).unwrap();
    assert!(!tree.join("models").exists());
    std::fs::remove_dir_all(tree).unwrap();
}

#[test]
fn a_mocked_folder_has_a_random_name() {
    let folder = Folder::new("/app/storage/new").mocked_values();

    assert_ne!(folder.name, "new");
    assert_eq!(folder.base, folder.name);
    assert_eq!(
        folder.path,
        PathBuf::from("/app/storage").join(&folder.name)
    );
    assert_eq!(Folder::new("src").mocked_values().name, "src");
}

#[test]
fn the_keys_of_the_json_are_in_snake_case() {
    let json = Folder::new("/app/storage").to_json();

    assert_eq!(json["folder_exists"], false);
    assert_eq!(json["is_copy"], false);
    assert_eq!(json["original_name"], "storage");
    assert!(
        json.as_object()
            .unwrap()
            .keys()
            .all(|key| !key.contains(char::is_uppercase))
    );
}
