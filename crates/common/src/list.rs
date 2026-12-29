use std::collections::HashSet;
use std::hash::Hash;

use indexmap::IndexMap;

use crate::random;

/// Methods that Rust does not have for lists, in any `Vec` or slice.
///
/// For the rest, use the methods of Rust: `.iter().map()`, `.filter()`, `.sum()`,
/// `.sort_by_key()`, `.chunks()` and others.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let tags = vec!["rust", "node", "rust"];
///
/// assert_eq!(tags.unique(), ["rust", "node"]);
/// assert!(tags.random().is_some());
/// ```
pub trait List<T> {
    /// One of the items, chosen at random. It is `None` when the list is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let colors = ["red", "blue"];
    ///
    /// assert!(colors.contains(colors.random().unwrap()));
    /// ```
    fn random(&self) -> Option<&T>;

    /// Put the items in a random order.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let mut numbers = vec![1, 2, 3];
    ///
    /// numbers.shuffle();
    ///
    /// assert_eq!(numbers.len(), 3);
    /// ```
    fn shuffle(&mut self);

    /// The items without the repeated ones, in the order they first appear.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(vec![1, 1, 2, 3, 3].unique(), [1, 2, 3]);
    /// ```
    fn unique(&self) -> Vec<T>
    where
        T: Eq + Hash + Clone;

    /// The items without the ones that repeat a key, in the order they first appear.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let users = vec![json!({ "name": "Ana" }), json!({ "name": "Bia" }), json!({ "name": "Ana" })];
    ///
    /// assert_eq!(users.unique_by(|user| user["name"].to_string()).len(), 2);
    /// ```
    fn unique_by<K: Eq + Hash>(&self, key: impl FnMut(&T) -> K) -> Vec<T>
    where
        T: Clone;

    /// The items in groups that share a key. The groups are in the order they first
    /// appear.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let words = vec!["apple", "avocado", "banana"];
    /// let groups = words.group_by(|word| word.chars().next());
    ///
    /// assert_eq!(groups[&Some('a')], ["apple", "avocado"]);
    /// ```
    fn group_by<K: Eq + Hash>(&self, key: impl FnMut(&T) -> K) -> IndexMap<K, Vec<T>>
    where
        T: Clone;

    /// The items by a key, such as the identifier. When two have the same key, the last
    /// one wins.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let users = vec![json!({ "id": 7, "name": "Ana" })];
    /// let by_id = users.key_by(|user| user["id"].as_u64());
    ///
    /// assert_eq!(by_id[&Some(7)]["name"], "Ana");
    /// ```
    fn key_by<K: Eq + Hash>(&self, key: impl FnMut(&T) -> K) -> IndexMap<K, T>
    where
        T: Clone;
}

impl<T> List<T> for [T] {
    fn random(&self) -> Option<&T> {
        match self.len() {
            0 => None,
            size => self.get(random::index(size)),
        }
    }

    fn shuffle(&mut self) {
        // Fisher and Yates: each order has the same chance.
        for last in (1..self.len()).rev() {
            self.swap(last, random::index(last + 1));
        }
    }

    fn unique(&self) -> Vec<T>
    where
        T: Eq + Hash + Clone,
    {
        let mut seen = HashSet::new();

        self.iter()
            .filter(|item| seen.insert(*item))
            .cloned()
            .collect()
    }

    fn unique_by<K: Eq + Hash>(&self, mut key: impl FnMut(&T) -> K) -> Vec<T>
    where
        T: Clone,
    {
        let mut seen = HashSet::new();

        self.iter()
            .filter(|item| seen.insert(key(item)))
            .cloned()
            .collect()
    }

    fn group_by<K: Eq + Hash>(&self, mut key: impl FnMut(&T) -> K) -> IndexMap<K, Vec<T>>
    where
        T: Clone,
    {
        let mut groups: IndexMap<K, Vec<T>> = IndexMap::new();

        for item in self {
            groups.entry(key(item)).or_default().push(item.clone());
        }

        groups
    }

    fn key_by<K: Eq + Hash>(&self, mut key: impl FnMut(&T) -> K) -> IndexMap<K, T>
    where
        T: Clone,
    {
        self.iter().map(|item| (key(item), item.clone())).collect()
    }
}
