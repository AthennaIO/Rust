use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};

/// The page to show, and the address used in the links.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaginationOptions {
    /// The page, starting at 0.
    pub page: u64,
    /// How many items each page has. It is 10 when not informed.
    pub limit: u64,
    /// The address of the list, such as `https://api.com/products`. It is `/` when not
    /// informed.
    pub resource_url: String,
}

impl Default for PaginationOptions {
    fn default() -> Self {
        Self {
            page: 0,
            limit: 10,
            resource_url: "/".to_string(),
        }
    }
}

/// A page of a list, with how many items and pages there are, and links to the others.
/// Without the total, as a page of a table too big to count, the totals and the last link
/// are `None`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let options = PaginationOptions { resource_url: "/products".to_string(), ..Default::default() };
/// let page = PaginatedResponse::new(vec!["a", "b"], 12, &options);
///
/// assert_eq!(page.meta.total_pages, Some(2));
/// assert_eq!(page.links.next, "/products?page=1&limit=10");
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaginatedResponse<T> {
    /// The numbers of the page.
    pub meta: PaginationMeta,
    /// The links to the first, previous, next and last pages.
    pub links: PaginationLinks,
    /// The items of the page.
    pub data: Vec<T>,
}

/// The numbers of a [`PaginatedResponse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaginationMeta {
    /// How many items this page has.
    pub item_count: u64,
    /// How many items the whole list has, or `None` when the list was not counted.
    pub total_items: Option<u64>,
    /// How many pages there are, or `None` when the list was not counted.
    pub total_pages: Option<u64>,
    /// The page, starting at 0.
    pub current_page: u64,
    /// How many items each page has.
    pub items_per_page: u64,
    /// Whether a page with items comes after this one.
    pub has_next_page: bool,
}

/// The links of a [`PaginatedResponse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaginationLinks {
    /// The first page.
    pub first: String,
    /// The page before this one, or this one when it is the first.
    pub previous: String,
    /// The page after this one, or this one when it is the last.
    pub next: String,
    /// The last page with items, or `None` when the list was not counted.
    pub last: Option<String>,
}

impl<T> PaginatedResponse<T> {
    /// Create a page from its items and the size of the whole list.
    ///
    /// The pages start at 0. A limit of 0 is the same as 1.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let options = PaginationOptions { page: 1, ..Default::default() };
    /// let page = PaginatedResponse::new(vec![11], 11, &options);
    ///
    /// assert_eq!(page.links.previous, "/?page=0&limit=10");
    /// assert_eq!(page.links.next, "/?page=1&limit=10");
    /// assert_eq!(page.links.last.as_deref(), Some("/?page=1&limit=10"));
    /// ```
    pub fn new(data: Vec<T>, total: u64, options: &PaginationOptions) -> Self {
        let limit = options.limit.max(1);
        let total_pages = total.div_ceil(limit);
        let last = total_pages.saturating_sub(1);
        let current = options.page;
        let link = |page: u64| page_link(options, page, limit);

        Self {
            meta: PaginationMeta {
                item_count: data.len() as u64,
                total_items: Some(total),
                total_pages: Some(total_pages),
                current_page: current,
                items_per_page: limit,
                has_next_page: current.saturating_add(1) < total_pages,
            },
            links: PaginationLinks {
                first: first_link(&options.resource_url, limit),
                previous: link(current.saturating_sub(1).min(last)),
                next: link(current.saturating_add(1).min(last)),
                last: Some(link(last)),
            },
            data,
        }
    }

    /// Create a page of a list that was not counted, as a table too big to count: its
    /// items, and whether a page comes after it, as when one item more than the page was
    /// read.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let options = PaginationOptions { page: 2, limit: 2, resource_url: "/users".to_string() };
    /// let page = PaginatedResponse::without_total(vec!["Ana", "Lima"], true, &options);
    ///
    /// assert_eq!(page.meta.total_items, None);
    /// assert_eq!(page.links.next, "/users?page=3&limit=2");
    /// assert_eq!(page.links.last, None);
    /// ```
    pub fn without_total(data: Vec<T>, has_next_page: bool, options: &PaginationOptions) -> Self {
        let limit = options.limit.max(1);
        let current = options.page;
        let next = if has_next_page {
            current.saturating_add(1)
        } else {
            current
        };

        Self {
            meta: PaginationMeta {
                item_count: data.len() as u64,
                total_items: None,
                total_pages: None,
                current_page: current,
                items_per_page: limit,
                has_next_page,
            },
            links: PaginationLinks {
                first: first_link(&options.resource_url, limit),
                previous: page_link(options, current.saturating_sub(1), limit),
                next: page_link(options, next, limit),
                last: None,
            },
            data,
        }
    }

    /// Change each item, keeping the numbers and the links.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let page = PaginatedResponse::new(vec![1, 2], 2, &PaginationOptions::default());
    ///
    /// assert_eq!(page.map(|id| format!("user {id}")).data, ["user 1", "user 2"]);
    /// ```
    pub fn map<U>(self, change: impl FnMut(T) -> U) -> PaginatedResponse<U> {
        PaginatedResponse {
            meta: self.meta,
            links: self.links,
            data: self.data.into_iter().map(change).collect(),
        }
    }
}

/// A page of a list that starts after the last item of the page before it, or before the
/// first item of the page after it: a cursor says where. It reads a big table fast, and a row
/// added while the client reads it never moves the pages. Without the total, `total_items`
/// is `None`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let options = PaginationOptions { limit: 2, resource_url: "/posts".to_string(), ..Default::default() };
/// let page = CursorPaginatedResponse::new(vec!["a", "b"], Some(5), None, Some("eyJpZCI6Mn0".to_string()), &options);
///
/// assert_eq!(page.meta.next_cursor.as_deref(), Some("eyJpZCI6Mn0"));
/// assert_eq!(page.links.next.as_deref(), Some("/posts?cursor=eyJpZCI6Mn0&limit=2"));
/// assert_eq!(page.links.previous, None);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CursorPaginatedResponse<T> {
    /// The numbers and the cursors of the page.
    pub meta: CursorPaginationMeta,
    /// The links to the first, previous and next pages.
    pub links: CursorPaginationLinks,
    /// The items of the page.
    pub data: Vec<T>,
}

/// The numbers and the cursors of a [`CursorPaginatedResponse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorPaginationMeta {
    /// How many items this page has.
    pub item_count: u64,
    /// How many items the whole list has, or `None` when the list was not counted.
    pub total_items: Option<u64>,
    /// How many items each page has.
    pub items_per_page: u64,
    /// The cursor of the page after this one, or `None` when it is the last.
    pub next_cursor: Option<String>,
    /// The cursor of the page before this one, or `None` when it is the first.
    pub previous_cursor: Option<String>,
}

/// The links of a [`CursorPaginatedResponse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorPaginationLinks {
    /// The first page. It has only the `limit`.
    pub first: String,
    /// The page before this one, or `None` when it is the first.
    pub previous: Option<String>,
    /// The page after this one, or `None` when it is the last.
    pub next: Option<String>,
}

impl<T> CursorPaginatedResponse<T> {
    /// Create a page from its items, the size of the whole list when it was counted, and
    /// the cursors of the pages before and after it. Of the options, only the `limit` and
    /// the `resource_url` count: a cursor says where a page starts, not the `page`.
    ///
    /// A limit of 0 is the same as 1.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let options = PaginationOptions { resource_url: "/posts?tag=rust".to_string(), ..Default::default() };
    /// let page = CursorPaginatedResponse::new(vec![1], None, Some("b".to_string()), None, &options);
    ///
    /// assert_eq!(page.links.first, "/posts?tag=rust&limit=10");
    /// assert_eq!(page.links.previous.as_deref(), Some("/posts?tag=rust&cursor=b&limit=10"));
    /// assert_eq!(page.meta.total_items, None);
    /// ```
    pub fn new(
        data: Vec<T>,
        total: Option<u64>,
        previous: Option<String>,
        next: Option<String>,
        options: &PaginationOptions,
    ) -> Self {
        let limit = options.limit.max(1);
        let url = &options.resource_url;
        let link = |cursor: &Option<String>| {
            cursor.as_ref().map(|cursor| {
                let cursor = utf8_percent_encode(cursor, CURSOR);

                format!("{url}{}cursor={cursor}&limit={limit}", separator(url))
            })
        };

        Self {
            links: CursorPaginationLinks {
                first: first_link(url, limit),
                previous: link(&previous),
                next: link(&next),
            },
            meta: CursorPaginationMeta {
                item_count: data.len() as u64,
                total_items: total,
                items_per_page: limit,
                next_cursor: next,
                previous_cursor: previous,
            },
            data,
        }
    }

    /// Change each item, keeping the numbers, the cursors and the links.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let page = CursorPaginatedResponse::new(vec![1, 2], None, None, None, &PaginationOptions::default());
    ///
    /// assert_eq!(page.map(|id| id * 10).data, [10, 20]);
    /// ```
    pub fn map<U>(self, change: impl FnMut(T) -> U) -> CursorPaginatedResponse<U> {
        CursorPaginatedResponse {
            meta: self.meta,
            links: self.links,
            data: self.data.into_iter().map(change).collect(),
        }
    }
}

/// What a cursor keeps as it is in a link: the letters of URL-safe base64.
const CURSOR: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_');

/// `?` before the query of a link, or `&` when the address already has one.
fn separator(url: &str) -> char {
    if url.contains('?') { '&' } else { '?' }
}

fn first_link(url: &str, limit: u64) -> String {
    format!("{url}{}limit={limit}", separator(url))
}

fn page_link(options: &PaginationOptions, page: u64, limit: u64) -> String {
    let url = &options.resource_url;

    format!("{url}{}page={page}&limit={limit}", separator(url))
}
