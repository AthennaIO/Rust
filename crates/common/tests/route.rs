//! Tests of `Route`, from the ones of Node.js.

use athenna_common::{CommonError, Route};

const PATH: &str = "/users/1/posts?page=1&limit=10&created_at=1995-12-17T03:24:00";

#[test]
fn gets_the_query_of_a_route() {
    assert_eq!(
        Route::get_query_string(PATH),
        Some("?page=1&limit=10&created_at=1995-12-17T03:24:00")
    );
}

#[test]
fn removes_the_query_of_a_route() {
    assert_eq!(Route::remove_query_params(PATH), "/users/1/posts");
    assert_eq!(
        Route::remove_query_params(Route::remove_query_params(PATH)),
        "/users/1/posts"
    );
}

#[test]
fn gets_the_values_of_the_query() {
    let query = Route::get_query_params_value(PATH);

    assert_eq!(query["page"], "1");
    assert_eq!(query["limit"], "10");
    assert_eq!(query["created_at"], "1995-12-17T03:24:00");
}

#[test]
fn a_route_without_query_has_no_names_and_values() {
    assert!(Route::get_query_params_name("/users/1/posts").is_empty());
    assert!(Route::get_query_params_value("/users/1/posts").is_empty());
}

#[test]
fn gets_the_names_of_the_query() {
    assert_eq!(
        Route::get_query_params_name(PATH),
        ["page", "limit", "created_at"]
    );
}

#[test]
fn gets_the_values_of_the_params() {
    let params = Route::get_params_value(
        "/users/:id/posts/:post_id?page=1&limit=10",
        "/users/1/posts/2?page=1&limit=10",
    )
    .unwrap();

    assert_eq!(params["id"], "1");
    assert_eq!(params["post_id"], "2");
    assert_eq!(params.len(), 2);
}

#[test]
fn a_path_with_other_parts_does_not_match() {
    let error = Route::get_params_value("/users/:id/posts/:post_id", "/users/1/posts/2/extra");

    assert_eq!(
        error,
        Err(CommonError::RouteMatch(
            "/users/:id/posts/:post_id".to_string()
        ))
    );
    assert!(!error.unwrap_err().to_string().contains("extra"));
}

#[test]
fn gets_the_names_of_the_params() {
    assert_eq!(
        Route::get_params_name("/users/:id/posts/:post_id?page=1&limit=10"),
        ["id", "post_id"]
    );
    // Node.js takes `a:b` as a param named `ab`, which `get_params_value()` does not.
    assert!(Route::get_params_name("/files/a:b").is_empty());
}

#[test]
fn the_matcher_recognizes_the_paths_of_a_route() {
    let matcher = Route::create_matcher("/users/:id/posts/:post_id?page=1&limit=10");

    assert!(matcher.is_match("/users/1/posts/tests"));
    assert!(!matcher.is_match("/users/1/posts/2/oi"));
    assert!(matcher.is_match(&format!("/users/{}/posts/1", uuid::Uuid::new_v4())));

    let root = Route::create_matcher("/");

    assert!(root.is_match("/"));
    assert!(!root.is_match("/users/1/posts/tests"));
}

#[test]
fn the_matcher_compares_the_text_of_the_route_as_it_is() {
    // Before 5.38.0 of Node.js, the route was a regular expression, so `.` matched any
    // letter.
    let matcher = Route::create_matcher("/files/report.pdf");

    assert!(matcher.is_match("/files/report.pdf"));
    assert!(!matcher.is_match("/files/reportXpdf"));

    for route in ["/c++", "/a(b", "/a[b]", "/files/*", "/$10"] {
        assert!(Route::create_matcher(route).is_match(route), "{route}");
        assert!(
            !Route::create_matcher(route).is_match(&format!("{route}x")),
            "{route}"
        );
    }

    assert!(Route::create_matcher("/c++/:id").is_match("/c++/1"));
}

#[test]
fn a_param_that_is_not_valid_percent_encoding_stays_as_it_is() {
    assert_eq!(
        Route::get_params_value("/files/:name", "/files/100%zz").unwrap()["name"],
        "100%zz"
    );
    assert_eq!(
        Route::get_params_value("/files/:name", "/files/a%20b").unwrap()["name"],
        "a b"
    );
}

#[test]
fn only_the_parts_that_start_with_a_colon_are_params() {
    assert_eq!(Route::get_params_name("/users/a:b/:id"), ["id"]);
    assert_eq!(
        Route::get_params_value("/users/a:b/:id", "/users/a:b/10").unwrap()["id"],
        "10"
    );
}

#[test]
fn a_route_with_symbols_and_a_wrong_query_do_not_fail() {
    let matcher = Route::create_matcher("/c++");

    assert!(matcher.is_match("/c++"));
    assert!(!matcher.is_match("/cc"));
    let path = "/users?a=%zz&b%zz=1&c=x+y%zz&d=x+y%20z";
    let values = Route::get_query_params_value(path);
    let values: Vec<(&str, &str)> = values
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();

    assert_eq!(Route::get_query_params_name(path), ["a", "b%zz", "c", "d"]);
    assert_eq!(
        values,
        [("a", "%zz"), ("b%zz", "1"), ("c", "x y%zz"), ("d", "x y z")]
    );
}
