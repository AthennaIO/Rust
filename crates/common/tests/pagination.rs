//! Tests of `PaginatedResponse` and `CursorPaginatedResponse`.

use athenna_common::Route;
use athenna_common::prelude::*;

fn options(page: u64) -> PaginationOptions {
    PaginationOptions {
        page,
        limit: 10,
        resource_url: "https://my-api.com/products".to_string(),
    }
}

#[test]
fn creates_the_first_page() {
    let items: Vec<Value> = (0..10).map(|id| json!({ "id": id })).collect();
    let page = PaginatedResponse::new(items.clone(), 11, &options(0));

    assert_eq!(page.data, items);
    assert_eq!(
        serde_json::to_value(&page.meta).unwrap(),
        json!({
            "item_count": 10,
            "total_items": 11,
            "total_pages": 2,
            "current_page": 0,
            "items_per_page": 10,
            "has_next_page": true
        })
    );
    assert_eq!(page.links.first, "https://my-api.com/products?limit=10");
    assert_eq!(
        page.links.previous,
        "https://my-api.com/products?page=0&limit=10"
    );
    assert_eq!(
        page.links.next,
        "https://my-api.com/products?page=1&limit=10"
    );
}

/// Node.js gives `page=2` here, a page without items, because the pages start at 0.
#[test]
fn the_last_link_is_the_last_page_with_items() {
    let page = PaginatedResponse::new(vec![json!(1)], 11, &options(1));

    assert_eq!(
        page.links.last.as_deref(),
        Some("https://my-api.com/products?page=1&limit=10")
    );
    assert!(!page.meta.has_next_page);
    assert_eq!(
        page.links.next,
        "https://my-api.com/products?page=1&limit=10"
    );
    assert_eq!(
        page.links.previous,
        "https://my-api.com/products?page=0&limit=10"
    );
}

#[test]
fn pages_in_the_middle_and_after_the_end() {
    let middle = PaginatedResponse::new(vec![json!(1)], 50, &options(2));

    assert_eq!(
        (middle.links.previous.as_str(), middle.links.next.as_str()),
        (
            "https://my-api.com/products?page=1&limit=10",
            "https://my-api.com/products?page=3&limit=10"
        )
    );

    let after = PaginatedResponse::<Value>::new(vec![], 50, &options(99));

    assert!(after.links.previous.ends_with("page=4&limit=10"));
    assert!(after.links.next.ends_with("page=4&limit=10"));
}

#[test]
fn empty_lists_and_impossible_limits() {
    let empty = PaginatedResponse::<Value>::new(vec![], 0, &PaginationOptions::default());

    assert_eq!(empty.meta.total_pages, Some(0));
    assert_eq!(empty.links.last.as_deref(), Some("/?page=0&limit=10"));
    assert!(!empty.meta.has_next_page);

    let no_limit = PaginatedResponse::new(
        vec![1],
        3,
        &PaginationOptions {
            limit: 0,
            ..Default::default()
        },
    );

    assert_eq!(
        (no_limit.meta.items_per_page, no_limit.meta.total_pages),
        (1, Some(3))
    );

    let huge = PaginatedResponse::<Value>::new(
        vec![],
        u64::MAX,
        &PaginationOptions {
            page: u64::MAX,
            ..Default::default()
        },
    );

    assert!(
        huge.links
            .next
            .contains(&format!("page={}", huge.meta.total_pages.unwrap_or(0) - 1))
    );
}

#[test]
fn keeps_the_query_of_the_address() {
    let options = PaginationOptions {
        resource_url: "/products?tag=new".to_string(),
        ..Default::default()
    };
    let page = PaginatedResponse::new(vec![1], 1, &options);

    assert_eq!(page.links.first, "/products?tag=new&limit=10");
    assert_eq!(
        page.links.last.as_deref(),
        Some("/products?tag=new&page=0&limit=10")
    );
}

#[test]
fn writes_the_json_in_snake_case_and_changes_the_items() {
    let page =
        PaginatedResponse::new(vec![1, 2], 2, &PaginationOptions::default()).map(|id| id * 10);
    let json = serde_json::to_value(&page).unwrap();

    assert_eq!(
        json.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["meta", "links", "data"]
    );
    assert_eq!(json["data"], json!([10, 20]));
    assert_eq!(
        serde_json::from_value::<PaginatedResponse<u8>>(json).unwrap(),
        page
    );
}

/// The pages of `previous`, `next` and `last`, from the test of Node.js.
#[test]
fn the_links_point_to_the_last_page_with_items() {
    let page = |link: &str| -> u64 { Route::get_query_params_value(link)["page"].parse().unwrap() };

    for (total, current, expected) in [
        (11, 1, [0, 1, 1]),
        (5, 0, [0, 0, 0]),
        (0, 0, [0, 0, 0]),
        (50, 2, [1, 3, 4]),
        (50, 99, [4, 4, 4]),
    ] {
        let options = PaginationOptions {
            page: current,
            limit: 10,
            resource_url: "/users".to_string(),
        };
        let links = PaginatedResponse::<Value>::new(vec![], total, &options).links;

        assert_eq!(
            [
                page(&links.previous),
                page(&links.next),
                page(links.last.as_deref().unwrap_or_default())
            ],
            expected,
            "{total} {current}"
        );
    }
}

#[test]
fn a_page_without_the_total_knows_only_whether_another_comes() {
    let more = PaginatedResponse::without_total(vec![json!(1)], true, &options(2));
    let last = PaginatedResponse::without_total(vec![json!(1)], false, &options(2));

    assert_eq!(
        serde_json::to_value(&more.meta).unwrap(),
        json!({
            "item_count": 1,
            "total_items": null,
            "total_pages": null,
            "current_page": 2,
            "items_per_page": 10,
            "has_next_page": true
        })
    );
    assert_eq!(more.links.first, "https://my-api.com/products?limit=10");
    assert!(more.links.previous.ends_with("page=1&limit=10"));
    assert!(more.links.next.ends_with("page=3&limit=10"));
    assert_eq!(more.links.last, None);
    assert!(last.links.next.ends_with("page=2&limit=10"));
    assert_eq!(
        serde_json::to_value(&last.links).unwrap()["last"],
        json!(null)
    );
}

#[test]
fn a_cursor_page_links_to_its_cursors() {
    let options = PaginationOptions {
        page: 7,
        limit: 0,
        resource_url: "/posts?tag=new".to_string(),
    };
    let page = CursorPaginatedResponse::new(
        vec![json!(1), json!(2)],
        Some(9),
        Some("eyJpZCI6MX0".to_string()),
        Some("a+b/c=".to_string()),
        &options,
    );

    assert_eq!(
        serde_json::to_value(&page).unwrap(),
        json!({
            "meta": {
                "item_count": 2,
                "total_items": 9,
                "items_per_page": 1,
                "next_cursor": "a+b/c=",
                "previous_cursor": "eyJpZCI6MX0"
            },
            "links": {
                "first": "/posts?tag=new&limit=1",
                "previous": "/posts?tag=new&cursor=eyJpZCI6MX0&limit=1",
                "next": "/posts?tag=new&cursor=a%2Bb%2Fc%3D&limit=1"
            },
            "data": [1, 2]
        })
    );

    let first = CursorPaginatedResponse::<Value>::new(vec![], None, None, None, &options);
    let json = serde_json::to_value(&first).unwrap();

    assert_eq!(json["links"]["previous"], json!(null));
    assert_eq!(json["links"]["next"], json!(null));
    assert_eq!(json["meta"]["total_items"], json!(null));
    assert_eq!(
        serde_json::from_value::<CursorPaginatedResponse<Value>>(json).unwrap(),
        first
    );
    assert_eq!(page.map(|item| item.to_string()).data, ["1", "2"]);
}

#[test]
fn the_options_read_snake_case() {
    let options: PaginationOptions =
        serde_json::from_value(json!({ "page": 2, "resource_url": "/users" })).unwrap();

    assert_eq!(
        (options.page, options.limit, options.resource_url.as_str()),
        (2, 10, "/users")
    );
}
