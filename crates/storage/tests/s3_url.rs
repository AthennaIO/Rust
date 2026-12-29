//! The public URLs of an S3 disk, built and read without S3.

use athenna_storage::{DiskConfig, S3UrlHelper};

fn photos() -> DiskConfig {
    DiskConfig::s3("photos".into())
}

#[test]
fn the_url_has_the_bucket_and_the_region_in_the_host() {
    let disk = photos().region("sa-east-1".into());

    assert_eq!(
        S3UrlHelper::build_url(&disk, "users/1.png"),
        "https://photos.s3.sa-east-1.amazonaws.com/users/1.png"
    );
}

#[test]
fn the_url_without_a_region_has_only_the_bucket() {
    assert_eq!(
        S3UrlHelper::build_url(&photos(), "a.png"),
        "https://photos.s3.amazonaws.com/a.png"
    );
}

#[test]
fn an_empty_region_is_no_region() {
    assert_eq!(
        S3UrlHelper::build_url(&photos().region("".into()), "a.png"),
        "https://photos.s3.amazonaws.com/a.png"
    );
}

#[test]
fn the_url_of_the_disk_wins() {
    let disk = photos()
        .region("sa-east-1".into())
        .url("https://cdn.example.com/files/".into());

    assert_eq!(
        S3UrlHelper::build_url(&disk, "/a b.png"),
        "https://cdn.example.com/files/a%20b.png"
    );
}

#[test]
fn the_endpoint_has_the_bucket_in_the_path() {
    let disk = photos().endpoint("http://localhost:9000//".into());

    assert_eq!(
        S3UrlHelper::build_url(&disk, "a.png"),
        "http://localhost:9000/photos/a.png"
    );
}

#[test]
fn a_url_with_the_bucket_and_the_region_in_the_host_is_read() {
    assert_eq!(
        S3UrlHelper::parse_url(
            &photos(),
            "https://photos.s3.sa-east-1.amazonaws.com/users/1%20a.png"
        )
        .as_deref(),
        Some("users/1 a.png")
    );
}

#[test]
fn a_url_with_only_the_bucket_in_the_host_is_read() {
    assert_eq!(
        S3UrlHelper::parse_url(&photos(), "https://photos.s3.amazonaws.com/a.png").as_deref(),
        Some("a.png")
    );
}

#[test]
fn a_url_of_the_old_hosts_with_a_dash_is_read() {
    assert_eq!(
        S3UrlHelper::parse_url(&photos(), "https://photos.s3-eu-west-1.amazonaws.com/a.png")
            .as_deref(),
        Some("a.png")
    );
}

#[test]
fn a_url_with_the_bucket_in_the_path_and_a_region_is_read() {
    assert_eq!(
        S3UrlHelper::parse_url(&photos(), "https://s3.sa-east-1.amazonaws.com/photos/a.png")
            .as_deref(),
        Some("a.png")
    );
}

#[test]
fn a_url_with_the_bucket_in_the_path_is_read() {
    assert_eq!(
        S3UrlHelper::parse_url(&photos(), "https://s3.amazonaws.com/photos/users/a.png").as_deref(),
        Some("users/a.png")
    );
}

#[test]
fn a_url_of_the_url_of_the_disk_is_read() {
    let disk = photos().url("https://cdn.example.com/files".into());

    assert_eq!(
        S3UrlHelper::parse_url(&disk, "https://cdn.example.com/files/a.png").as_deref(),
        Some("a.png")
    );
}

#[test]
fn a_url_of_the_endpoint_is_read() {
    let disk = photos().endpoint("http://localhost:9000".into());

    assert_eq!(
        S3UrlHelper::parse_url(&disk, "http://localhost:9000/photos/a.png").as_deref(),
        Some("a.png")
    );
}

#[test]
fn the_query_is_left_out() {
    assert_eq!(
        S3UrlHelper::parse_url(
            &photos(),
            "https://photos.s3.amazonaws.com/a.png?X-Amz-Signature=1"
        )
        .as_deref(),
        Some("a.png")
    );
}

#[test]
fn a_url_of_another_site_is_not_of_the_disk() {
    assert_eq!(
        S3UrlHelper::parse_url(&photos(), "https://example.com/photos/a.png"),
        None
    );
}

#[test]
fn a_url_of_another_bucket_is_not_of_the_disk() {
    assert_eq!(
        S3UrlHelper::parse_url(&photos(), "https://videos.s3.amazonaws.com/a.png"),
        None
    );
    assert_eq!(
        S3UrlHelper::parse_url(&photos(), "https://s3.amazonaws.com/videos/a.png"),
        None
    );
}

#[test]
fn a_url_without_a_key_has_none() {
    assert_eq!(
        S3UrlHelper::parse_url(&photos(), "https://photos.s3.amazonaws.com/"),
        None
    );
    assert_eq!(S3UrlHelper::parse_url(&photos(), ""), None);
}

#[test]
fn a_text_that_is_not_a_url_is_a_key() {
    assert_eq!(
        S3UrlHelper::parse_url(&photos(), "/users/a.png").as_deref(),
        Some("users/a.png")
    );
}

#[test]
fn a_key_with_special_characters_goes_and_comes_back() {
    let disk = photos().region("sa-east-1".into());

    for key in ["a b.png", "ação/ç.png", "a+b#c%d.png", "users/1/x?y.png"] {
        let url = S3UrlHelper::build_url(&disk, key);

        assert_eq!(
            S3UrlHelper::parse_url(&disk, &url).as_deref(),
            Some(key),
            "{url}"
        );
    }
}
