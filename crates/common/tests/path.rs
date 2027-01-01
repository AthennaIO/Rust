//! Tests of `Path`. Each test runs in its own process, so changing a folder here does
//! not change it for another test.

use std::path::PathBuf;

use athenna_common::prelude::*;

#[cfg(test)]
fn pwd() -> PathBuf {
    std::env::current_dir().unwrap()
}

#[test]
fn the_folders_start_where_the_program_runs() {
    assert_eq!(Path::pwd(""), pwd());
    assert_eq!(Path::views(""), pwd().join("resources/views"));
    assert_eq!(
        Path::views("users/index.html"),
        pwd().join("resources/views/users/index.html")
    );
    assert_eq!(Path::storage("app.log"), pwd().join("src/storage/app.log"));
    assert_eq!(Path::logs(""), pwd().join("src/storage/logs"));
    assert_eq!(Path::api_resources(""), pwd().join("src/resources"));
    assert_eq!(
        Path::static_files("app.css"),
        pwd().join("public/static/app.css")
    );
    assert_eq!(Path::migrations(""), pwd().join("src/database/migrations"));
}

#[test]
fn the_paths_are_cleaned_as_node_does() {
    assert_eq!(Path::views("a/../b/"), pwd().join("resources/views/b"));
    assert_eq!(Path::pwd("/x/"), pwd().join("x"));
    assert_eq!(Path::pwd("./a/./b"), pwd().join("a/b"));
    assert_eq!(Path::config("../app.rs"), pwd().join("src/app.rs"));
}

#[test]
fn a_folder_can_change() {
    Path::set_views("templates");

    assert_eq!(Path::views("home.html"), pwd().join("templates/home.html"));
    assert_eq!(Path::dirs().views, "templates");
}

#[test]
fn an_absolute_folder_is_used_as_it_is() {
    let tmp = std::env::temp_dir().join("athenna-logs");

    Path::set_logs(tmp.display().to_string());

    assert_eq!(Path::logs("app.log"), tmp.join("app.log"));
}

#[test]
fn many_folders_change_at_once() {
    Path::merge_dirs(|dirs| {
        dirs.public = "web".to_string();
        dirs.static_files = "web/files".to_string();
    });

    assert_eq!(Path::public(""), pwd().join("web"));
    assert_eq!(Path::static_files(""), pwd().join("web/files"));
}

#[test]
fn the_change_can_use_other_folders() {
    // The function runs without the lock, so calling `Path` inside it does not hang.
    Path::merge_dirs(|dirs| dirs.logs = Path::storage("other-logs").display().to_string());

    assert_eq!(Path::logs(""), pwd().join("src/storage/other-logs"));
}

#[test]
fn the_folders_come_from_the_json_of_athennarc() {
    let dirs: PathDirs = serde_json::from_value(json!({
        "views": "templates",
        "api_resources": "src/api",
        "static": "public/files",
    }))
    .unwrap();

    assert_eq!(dirs.views, "templates");
    assert_eq!(dirs.api_resources, "src/api");
    assert_eq!(dirs.static_files, "public/files");
    assert_eq!(dirs.models, "src/models");
    assert_eq!(
        serde_json::to_value(&dirs).unwrap()["static"],
        "public/files"
    );
}

#[test]
fn the_folders_of_the_system() {
    assert_eq!(Path::vm_tmp("a.txt"), std::env::temp_dir().join("a.txt"));
    assert!(Path::vm_home("").is_absolute());
    assert_eq!(Path::remove_ext("src/user.rs"), PathBuf::from("src/user"));
    assert_eq!(Path::remove_ext("a.d.ts"), PathBuf::from("a.d"));
}
