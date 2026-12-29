use serde::{Deserialize, Serialize};

/// The page to show, and the address used in the links.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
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
///
/// In JSON, the keys are in `camelCase`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let options = PaginationOptions { resource_url: "/products".to_string(), ..Default::default() };
/// let page = PaginatedResponse::new(vec!["a", "b"], 12, &options);
///
/// assert_eq!(page.meta.total_pages, 2);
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
#[serde(rename_all = "camelCase")]
pub struct PaginationMeta {
    /// How many items this page has.
    pub item_count: u64,
    /// How many items the whole list has.
    pub total_items: u64,
    /// How many pages there are.
    pub total_pages: u64,
    /// The page, starting at 0.
    pub current_page: u64,
    /// How many items each page has.
    pub items_per_page: u64,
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
    /// The last page with items.
    pub last: String,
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
    /// assert_eq!(page.links.last, "/?page=1&limit=10");
    /// ```
    pub fn new(data: Vec<T>, total: u64, options: &PaginationOptions) -> Self {
        let limit = options.limit.max(1);
        let total_pages = total.div_ceil(limit);
        let last = total_pages.saturating_sub(1);
        let current = options.page;
        let separator = if options.resource_url.contains('?') {
            '&'
        } else {
            '?'
        };
        let link = |page: u64| {
            format!(
                "{}{separator}page={page}&limit={limit}",
                options.resource_url
            )
        };

        Self {
            meta: PaginationMeta {
                item_count: data.len() as u64,
                total_items: total,
                total_pages,
                current_page: current,
                items_per_page: limit,
            },
            links: PaginationLinks {
                first: format!("{}{separator}limit={limit}", options.resource_url),
                previous: link(current.saturating_sub(1).min(last)),
                next: link(current.saturating_add(1).min(last)),
                last: link(last),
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
