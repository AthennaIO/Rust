use std::path::Path;

use super::{OWN, Page, list, read, search};

const TEXT: &str = "# Routing

> **TL;DR** Each route points to a method.

- [Named Routes](#named-routes)

## Named Routes

See [Cache](../../cache/guide/cache.md#redis), [Urls](urls.md) and [Rust](https://a.io/b.md).

```rust no_run
# use athenna::prelude::*;
#[routes]
## shown
Route::get(\"/\", home);
```

### The `route:list` Command

It lists them.

## Groups

A prefix.
";

fn pages() -> Vec<Page> {
    vec![
        Page::new("http", "errors", "# HTTP Errors\n"),
        Page::new("common", "errors", "# Error Handling\n"),
        Page::new("http", "routing", TEXT),
    ]
}

#[test]
fn a_page_shows_its_summary_and_its_sections() {
    let text = read(&pages(), "http/routing", false).unwrap();

    assert_eq!(
        text,
        "# Routing\n\n> **TL;DR** Each route points to a method.\n\n#named-routes\n  \
         #the-routelist-command\n#groups\n\nRead one with `athenna guide \
         http/routing#named-routes`, or the whole page with `--all`."
    );
}

#[test]
fn a_section_has_the_ones_inside_it_and_only_the_code_to_read() {
    let text = read(&pages(), "routing#named-routes", false).unwrap();

    assert!(text.contains("[Cache](cache/cache#redis), [Urls](http/urls)"));
    assert!(text.contains("(https://a.io/b.md)"));
    assert!(text.contains("```rust\n#[routes]\n# shown\nRoute::get"));
    assert!(text.contains("It lists them."));
    assert!(!text.contains("A prefix."));
}

#[test]
fn a_page_that_does_not_exist_says_what_to_do() {
    let error = |name: &str| read(&pages(), name, false).unwrap_err().message.clone();

    assert!(error("queue/jobs").contains("No page `queue/jobs`"));
    assert!(error("routing#names").contains("#named-routes"));
    assert_eq!(
        error("errors"),
        "Which one: `http/errors` or `common/errors`?"
    );
}

#[test]
fn a_search_finds_the_sections_with_all_the_words() {
    assert_eq!(search(&pages(), "Prefix").unwrap(), "http/routing#groups\n");
    assert_eq!(
        search(&pages(), "routing lists").unwrap(),
        "http/routing#the-routelist-command\n"
    );
    assert!(search(&pages(), "graphql").is_err());
    assert!(search(&pages(), "").is_err());
}

#[test]
fn the_list_has_every_page() {
    assert!(list(&pages()).starts_with("http/errors    HTTP Errors\n"));
}

#[test]
fn a_project_without_athenna_has_the_pages_of_this_command() {
    let list = list(&OWN.map(|(file, text)| Page::new("cli", file, text)));

    assert!(list.starts_with("cli/agents  Coding with AI Agents\n"));
    assert!(list.contains("`athenna guide cli/agents`"));
    assert!(list.contains("add `athenna-framework` to `Cargo.toml`"));
}

/// The project does not depend on this package, so nothing else would show a page that is
/// missing here.
#[test]
fn has_every_page_of_this_command() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("guide");
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();

    names.sort();
    assert_eq!(names, OWN.map(|(name, _)| format!("{name}.md")));
}
