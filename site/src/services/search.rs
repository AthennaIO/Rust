use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// How many results a search gives.
const LIMIT: usize = 12;

/// A title of the guide and the text under it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    /// The name of the page in the address.
    pub slug: String,
    /// The title of the page.
    pub page: String,
    /// The part of the menu.
    pub group: String,
    /// The title of the section, or of the page.
    pub title: String,
    /// The anchor of the section. The page itself has none.
    pub anchor: Option<String>,
    /// The text and the code.
    pub text: String,
}

/// One result of a search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    /// The title of the section, or of the page.
    pub title: String,
    /// The title of the page, or its part of the menu when the result is the page.
    pub page: String,
    /// Where a person reads it.
    pub url: String,
    /// Where an agent reads it.
    pub markdown: String,
    /// The piece of the text that has what you asked for.
    pub excerpt: String,
}

/// The search of the guide, in memory.
///
/// Every word must be in the section, in the page or in the code, where a word may be only
/// the start of another one: `valid` finds `validate`.
#[derive(Debug, Default)]
pub struct Index {
    entries: Vec<(Entry, Words)>,
    /// In how many sections each word is. A word that is everywhere says little.
    spread: BTreeMap<String, usize>,
}

#[derive(Debug)]
struct Words {
    title: Vec<String>,
    page: Vec<String>,
    text: BTreeMap<String, usize>,
}

impl Index {
    /// Read the entries once, so each search is only a comparison.
    ///
    /// # Examples
    ///
    /// ```
    /// use site::Index;
    ///
    /// assert!(Index::new(Vec::new()).find("route").is_empty());
    /// ```
    #[must_use]
    pub fn new(entries: Vec<Entry>) -> Self {
        let mut spread = BTreeMap::new();
        let entries = entries
            .into_iter()
            .map(|entry| {
                let mut text = BTreeMap::new();

                for word in split(&entry.text) {
                    *text.entry(word).or_default() += 1;
                }

                for word in text.keys() {
                    *spread.entry(word.clone()).or_default() += 1;
                }

                let words = Words {
                    title: split(&entry.title),
                    page: split(&entry.page),
                    text,
                };

                (entry, words)
            })
            .collect();

        Self { entries, spread }
    }

    /// The best results first. Without a word, the pages in the order of the menu.
    ///
    /// # Examples
    ///
    /// ```
    /// use site::{Guide, Index};
    ///
    /// let index = Index::new(Guide::load()?.entries());
    ///
    /// assert_eq!(index.find("route groups")[0].url, "/docs/routing#route-groups");
    /// # Ok::<(), athenna::prelude::Exception>(())
    /// ```
    #[must_use]
    pub fn find(&self, query: &str) -> Vec<Found> {
        let query = split(query);

        if query.is_empty() {
            return self
                .entries
                .iter()
                .filter(|(entry, _)| entry.anchor.is_none())
                .take(LIMIT)
                .map(|(entry, _)| entry.found(&query))
                .collect();
        }

        let mut found: Vec<_> = self
            .entries
            .iter()
            .filter_map(|(entry, words)| Some((self.score(entry, words, &query)?, entry)))
            .collect();

        // The sort is stable: equal results keep the order of the menu.
        found.sort_by(|(one, _), (two, _)| two.total_cmp(one));
        found
            .into_iter()
            .take(LIMIT)
            .map(|(_, entry)| entry.found(&query))
            .collect()
    }

    /// `None` when a word is missing.
    fn score(&self, entry: &Entry, words: &Words, query: &[String]) -> Option<f64> {
        let mut score = 0.0;

        for word in query {
            let title = best(&words.title, word) * 12.0;
            let page = best(&words.page, word) * if entry.anchor.is_none() { 10.0 } else { 3.0 };
            let text = self.text(words, word);

            if title + page + text == 0.0 {
                return None;
            }

            score += title + page + text;
        }

        // "cache" is first the page Cache, and then the sections with it in their title.
        if words.title == query {
            score += 10.0;
        }

        Some(score)
    }

    fn text(&self, words: &Words, word: &str) -> f64 {
        words
            .text
            .range(word.to_string()..)
            .take_while(|(text, _)| text.starts_with(word))
            .map(|(text, count)| {
                let spread = self.spread.get(text).copied().unwrap_or(1);
                let rare = (as_f64(self.entries.len()) / as_f64(spread)).ln_1p();
                let count = as_f64(*count);

                closeness(text, word) * rare * count / (count + 2.0)
            })
            .fold(0.0, f64::max)
    }
}

impl Entry {
    fn found(&self, query: &[String]) -> Found {
        let anchor = self
            .anchor
            .as_ref()
            .map_or_else(String::new, |anchor| format!("#{anchor}"));

        Found {
            title: self.title.clone(),
            page: if self.anchor.is_none() {
                self.group.clone()
            } else {
                self.page.clone()
            },
            url: format!("/docs/{}{anchor}", self.slug),
            markdown: format!("/docs/{}.md{anchor}", self.slug),
            excerpt: self.excerpt(query),
        }
    }

    /// The line with more of the words, and the ones after it.
    fn excerpt(&self, query: &[String]) -> String {
        let lines: Vec<&str> = self
            .text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        let hits = |line: &str| {
            let words = split(line);

            query.iter().filter(|word| best(&words, word) > 0.0).count()
        };
        let start = (0..lines.len())
            .rev()
            .max_by_key(|index| hits(lines[*index]))
            .unwrap_or_default();
        let text = lines[start.min(lines.len())..]
            .iter()
            .take(3)
            .map(|line| line.trim())
            .collect::<Vec<_>>()
            .join(" ");

        match text.char_indices().nth(240) {
            Some((end, _)) => format!("{}...", &text[..end]),
            None => text,
        }
    }
}

/// Lower case words. `Route::get` and `max_age` are also their parts.
fn split(text: &str) -> Vec<String> {
    let mut words = Vec::new();

    for word in text.split(|letter: char| !letter.is_alphanumeric() && letter != '_') {
        let word = word.trim_matches('_').to_lowercase();

        if word.is_empty() {
            continue;
        }

        if word.contains('_') {
            words.extend(
                word.split('_')
                    .filter(|part| !part.is_empty())
                    .map(String::from),
            );
        }

        words.push(word);
    }

    words
}

/// 1 for the same word, and less for the start of a longer one.
fn closeness(text: &str, word: &str) -> f64 {
    if text == word {
        1.0
    } else {
        0.4 + 0.4 * as_f64(word.len()) / as_f64(text.len())
    }
}

fn best(words: &[String], word: &str) -> f64 {
    words
        .iter()
        .filter(|text| text.starts_with(word))
        .map(|text| closeness(text, word))
        .fold(0.0, f64::max)
}

fn as_f64(number: usize) -> f64 {
    u32::try_from(number).map_or(f64::from(u32::MAX), f64::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(page: &str, title: &str, text: &str) -> Entry {
        Entry {
            slug: page.to_lowercase(),
            page: page.into(),
            group: "The Basics".into(),
            title: title.into(),
            anchor: (page != title).then(|| title.to_lowercase()),
            text: text.into(),
        }
    }

    fn index() -> Index {
        Index::new(vec![
            entry("Routing", "Routing", "What answers a request."),
            entry(
                "Routing",
                "Groups",
                "Route::group(|| {})\n.prefix(\"/admin\")",
            ),
            entry("Cache", "Cache", "Keep a value."),
            entry("Cache", "Locks", "A cache lock with max_age."),
        ])
    }

    fn titles(query: &str) -> Vec<String> {
        index()
            .find(query)
            .into_iter()
            .map(|found| found.title)
            .collect()
    }

    #[test]
    fn the_page_comes_before_its_sections() {
        assert_eq!(titles("cache"), ["Cache", "Locks"]);
    }

    #[test]
    fn finds_names_of_code() {
        assert_eq!(titles("Route::group"), ["Groups"]);
        assert_eq!(titles("max_age"), ["Locks"]);
        assert_eq!(titles("age"), ["Locks"]);
    }

    #[test]
    fn every_word_must_be_there() {
        assert_eq!(titles("cache lock"), ["Locks"]);
        assert!(titles("cache banana").is_empty());
    }

    #[test]
    fn without_a_word_it_gives_the_pages() {
        assert_eq!(titles("  "), ["Routing", "Cache"]);
    }

    #[test]
    fn a_result_says_where_to_read_and_why() {
        assert_eq!(
            index().find("admin")[0],
            Found {
                title: "Groups".into(),
                page: "Routing".into(),
                url: "/docs/routing#groups".into(),
                markdown: "/docs/routing.md#groups".into(),
                excerpt: ".prefix(\"/admin\")".into(),
            }
        );
    }
}
