//! Tests of `PaginatedResponse`.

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
        json!({ "itemCount": 10, "totalItems": 11, "totalPages": 2, "currentPage": 0, "itemsPerPage": 10 })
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
        page.links.last,
        "https://my-api.com/products?page=1&limit=10"
    );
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

    assert_eq!(empty.meta.total_pages, 0);
    assert_eq!(empty.links.last, "/?page=0&limit=10");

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
        (1, 3)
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
            .contains(&format!("page={}", huge.meta.total_pages - 1))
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
    assert_eq!(page.links.last, "/products?tag=new&page=0&limit=10");
}

#[test]
fn writes_the_json_of_node_and_changes_the_items() {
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
            [page(&links.previous), page(&links.next), page(&links.last)],
            expected,
            "{total} {current}"
        );
    }
}
