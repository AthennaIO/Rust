//! Tests of `Url`, from the ones of Node.js.

use athenna_common::prelude::*;

#[test]
fn checks_if_a_value_can_be_parsed_as_url() {
    assert!(Url::can_parse("https://athenna.io/docs"));
    assert!(!Url::can_parse("docs/storage"));
    assert!(!Url::can_parse(""));
}

#[test]
fn removes_the_slashes_at_the_start() {
    assert_eq!(
        Url::normalize_path("///avatars/user.png"),
        "avatars/user.png"
    );
    assert_eq!(Url::normalize_path("avatars/user.png"), "avatars/user.png");
}

#[test]
fn encodes_and_decodes_each_part_of_a_path() {
    let path = "folder/sub folder/file+name (1)#2.png";
    let encoded = "folder/sub%20folder/file%2Bname%20(1)%232.png";

    assert_eq!(Url::encode_path(path), encoded);
    assert_eq!(Url::decode_path(encoded), path);
    assert_eq!(Url::decode_path("%E0%A4%A"), "%E0%A4%A");
}

#[test]
fn joins_a_base_with_a_path() {
    let join = Url::join("https://cdn.example.com/", "/avatars/user 1.png");

    assert_eq!(join, "https://cdn.example.com/avatars/user%201.png");
    assert_eq!(
        Url::join("https://cdn.example.com/files", "a.png"),
        "https://cdn.example.com/files/a.png"
    );
    assert_eq!(
        Url::join("https://cdn.example.com", ""),
        "https://cdn.example.com/"
    );
}

#[test]
fn finds_the_path_of_a_url_inside_a_base() {
    let base = "https://cdn.example.com/files";
    let url = "https://cdn.example.com/files/avatars/user%201.png?w=200#x";

    assert_eq!(
        Url::path_from_base(url, base).as_deref(),
        Some("avatars/user 1.png")
    );
    assert_eq!(
        Url::path_from_base(
            "https://cdn.example.com/files/a.png",
            "https://cdn.example.com/files/"
        )
        .as_deref(),
        Some("a.png")
    );
    assert_eq!(
        Url::path_from_base("https://cdn.example.com/a.png", "https://cdn.example.com").as_deref(),
        Some("a.png")
    );
}

#[test]
fn a_url_outside_the_base_has_no_path() {
    let base = "https://cdn.example.com/files";

    for url in [
        "https://other.example.com/files/a.png",
        "http://cdn.example.com/files/a.png",
        "https://cdn.example.com/other/a.png",
        "https://cdn.example.com/files-2/a.png",
        "https://cdn.example.com/files/",
        "avatars/a.png",
    ] {
        assert_eq!(Url::path_from_base(url, base), None, "{url}");
    }

    assert_eq!(
        Url::path_from_base("https://cdn.example.com/files/a.png", "not a url"),
        None
    );
}

#[test]
fn join_and_path_from_base_go_back_and_forth() {
    let base = "https://cdn.example.com/files";
    let path = "folder/sub folder/file+name (1)#2.png";

    assert_eq!(
        Url::path_from_base(&Url::join(base, path), base).as_deref(),
        Some(path)
    );
}
