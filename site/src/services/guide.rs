use std::collections::HashMap;
use std::path::{Path as StdPath, PathBuf};

use athenna::prelude::*;
use serde::Serialize;

use super::markdown;
use super::search::Entry;

/// The address of the website.
pub(crate) const SITE: &str = "https://rust.athenna.io";

/// The files of the repository, for a link to something that is not a page.
pub(crate) const REPOSITORY: &str = "https://github.com/AthennaIO/Rust/blob/develop";

/// What the robots may read.
pub(crate) const ROBOTS: &str =
    "User-agent: *\nAllow: /\n\nSitemap: https://rust.athenna.io/sitemap.xml\n";

/// One page of the guide.
#[derive(Debug, Clone, Serialize)]
pub struct Page {
    /// The name in the address: `routing` in `/docs/routing`.
    pub slug: String,
    /// The name in the menu.
    pub title: String,
    /// The part of the menu that it is in.
    pub group: String,
    /// The file, from the root of the repository.
    pub file: String,
    /// The summary under the title, for the agents and the search engines.
    pub description: String,
    /// The command that adds what the page needs, when a new project does not have it.
    pub install: Option<String>,
    /// The titles inside the page.
    pub headings: Vec<Heading>,
    /// What an agent reads.
    #[serde(skip)]
    pub markdown: String,
}

/// A title inside a page.
#[derive(Debug, Clone, Serialize)]
pub struct Heading {
    /// 1 for the title of the page, 2 for its sections.
    pub level: usize,
    /// The anchor, as in `/docs/routing#route-groups`.
    pub id: String,
    /// The title.
    pub text: String,
    /// The text under it.
    #[serde(skip)]
    pub body: String,
}

/// The guide of Athenna, read from the repository in the order of `guide/menu.md`.
#[derive(Debug, Clone)]
pub struct Guide {
    /// Every page, in the order of the menu.
    pub pages: Vec<Page>,
    /// The version of Athenna, as `0.1`.
    pub version: String,
    /// How many Rust examples the guide has.
    pub examples: usize,
}

impl Guide {
    /// Read the menu and its pages.
    ///
    /// # Errors
    ///
    /// When a file of the menu does not exist, or two pages have the same address.
    ///
    /// # Examples
    ///
    /// ```
    /// use site::Guide;
    ///
    /// let guide = Guide::load()?;
    ///
    /// assert_eq!(guide.find("routing").unwrap().title, "Routing");
    /// # Ok::<(), athenna::prelude::Exception>(())
    /// ```
    pub fn load() -> Result<Self> {
        // The website is a folder of the repository.
        let root = Path::pwd("..");
        let menu = read(&root.join("guide/menu.md"))?;
        let items = items(&menu);
        let slugs: HashMap<PathBuf, String> = items
            .iter()
            .map(|item| (item.file.clone(), item.slug(&items)))
            .collect();
        let mut pages: Vec<Page> = Vec::new();
        let mut examples = 0;

        for item in &items {
            let source = read(&root.join(&item.file))?;
            let slug = slugs[&item.file].clone();

            if pages.iter().any(|page| page.slug == slug) {
                return Err(
                    Exception::new(format!("two pages have the address `{slug}`"))
                        .help("Change the name of one of them in guide/menu.md."),
                );
            }

            let install = install(&item.file);
            let markdown = markdown::publish(&source, &item.file, &slugs);
            let markdown = match &install {
                Some(command) => markdown::with_command(&markdown, command),
                None => markdown,
            };
            let headings = markdown::headings(&markdown);

            examples += markdown.matches("```rust\n").count();
            pages.push(Page {
                slug,
                title: item.title.clone(),
                group: item.group.clone(),
                file: item.file.display().to_string(),
                description: summary(&markdown),
                install,
                headings,
                markdown,
            });
        }

        Ok(Self {
            pages,
            version: env!("CARGO_PKG_VERSION")
                .rsplit_once('.')
                .map_or_else(String::new, |(version, _)| version.into()),
            examples,
        })
    }

    /// One page, by its name in the address.
    ///
    /// # Examples
    ///
    /// ```
    /// use site::Guide;
    ///
    /// assert!(Guide::load()?.find("nothing").is_none());
    /// # Ok::<(), athenna::prelude::Exception>(())
    /// ```
    #[must_use]
    pub fn find(&self, slug: &str) -> Option<&Page> {
        self.pages.iter().find(|page| page.slug == slug)
    }

    /// `llms.txt`: what Athenna is, and the summary of every page.
    ///
    /// # Examples
    ///
    /// ```
    /// use site::Guide;
    ///
    /// assert!(Guide::load()?.llms().starts_with("# Athenna\n"));
    /// # Ok::<(), athenna::prelude::Exception>(())
    /// ```
    #[must_use]
    pub fn llms(&self) -> String {
        let mut text = format!(
            "# Athenna\n\n\
             > Athenna is a Rust framework for many kinds of application on one foundation: APIs, \
             sites, real time with WebSockets, command line tools and serverless functions. It has \
             routing, validation, sessions, cache, storage, views, a console and tests, with one way \
             to do each thing.\n\n\
             Install it with `cargo add athenna-framework`, and call it `athenna` in the code. The \
             crate `athenna` of crates.io is another project.\n\n\
             Every page of the guide is Markdown: put `.md` at the end of its address. The text after \
             each link is its summary.\n\
             The whole guide in one file: {SITE}/llms-full.txt\n\
             Search the guide, in JSON: {SITE}/search?q=route+groups\n"
        );
        let mut group = "";

        for page in &self.pages {
            if page.group != group {
                group = &page.group;
                text.push_str(&format!("\n## {group}\n\n"));
            }

            text.push_str(&format!(
                "- [{}]({SITE}/docs/{}.md): {}\n",
                page.title, page.slug, page.description
            ));
        }

        text.push_str(&measured());
        text
    }

    /// `llms-full.txt`: the whole guide.
    ///
    /// # Examples
    ///
    /// ```
    /// use site::Guide;
    ///
    /// assert!(Guide::load()?.llms_full().contains("# Routing\n"));
    /// # Ok::<(), athenna::prelude::Exception>(())
    /// ```
    #[must_use]
    pub fn llms_full(&self) -> String {
        self.pages
            .iter()
            .map(|page| page.markdown.as_str())
            .collect::<Vec<_>>()
            .join("\n---\n\n")
    }

    /// `sitemap.xml`, for the search engines.
    ///
    /// # Examples
    ///
    /// ```
    /// use site::Guide;
    ///
    /// assert!(Guide::load()?.sitemap().contains("https://rust.athenna.io/docs/routing<"));
    /// # Ok::<(), athenna::prelude::Exception>(())
    /// ```
    #[must_use]
    pub fn sitemap(&self) -> String {
        let pages: String = self
            .pages
            .iter()
            .map(|page| format!("  <url><loc>{SITE}/docs/{}</loc></url>\n", page.slug))
            .collect();

        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n  \
             <url><loc>{SITE}/</loc></url>\n{pages}</urlset>\n"
        )
    }

    /// What the search reads: one entry for each title.
    ///
    /// # Examples
    ///
    /// ```
    /// use site::Guide;
    ///
    /// assert!(Guide::load()?.entries().iter().any(|entry| entry.title == "Route Groups"));
    /// # Ok::<(), athenna::prelude::Exception>(())
    /// ```
    #[must_use]
    pub fn entries(&self) -> Vec<Entry> {
        self.pages
            .iter()
            .flat_map(|page| {
                page.headings.iter().map(|heading| Entry {
                    slug: page.slug.clone(),
                    page: page.title.clone(),
                    group: page.group.clone(),
                    title: if heading.level == 1 {
                        page.title.clone()
                    } else {
                        heading.text.clone()
                    },
                    anchor: (heading.level > 1).then(|| heading.id.clone()),
                    // The first section is the answer to a search for the page.
                    text: if heading.level == 1 {
                        page.description.clone()
                    } else {
                        heading.body.clone()
                    },
                })
            })
            .collect()
    }
}

/// One line of the menu.
struct Item {
    title: String,
    group: String,
    file: PathBuf,
}

impl Item {
    /// The name in the address. `Getting Started` is also the name of a part of the menu, so
    /// it takes the name of its own part, as `testing-getting-started`.
    fn slug(&self, items: &[Item]) -> String {
        let is_shared = items.iter().any(|item| {
            item.group == self.title || item.file != self.file && item.title == self.title
        });
        let slug = markdown::anchor(&self.title);

        if is_shared {
            format!("{}-{slug}", markdown::anchor(&self.group))
        } else {
            slug
        }
    }
}

fn items(menu: &str) -> Vec<Item> {
    let mut group = String::new();
    let mut items = Vec::new();

    for line in menu.lines() {
        if let Some(name) = line.strip_prefix("- ## ") {
            group = name.trim().into();
        } else if let Some((title, target)) = line
            .trim_start()
            .strip_prefix("- [")
            .and_then(|link| link.trim_end().strip_suffix(')'))
            .and_then(|link| link.split_once("]("))
        {
            items.push(Item {
                title: title.into(),
                group: group.clone(),
                file: markdown::normalize(&StdPath::new("guide").join(target)),
            });
        }
    }

    items
}

/// The packages of the feature `core`, which every project has.
const CORE: [&str; 6] = ["artisan", "common", "config", "core", "ioc", "logger"];

/// The command that adds what a page needs. The feature has the name of the crate of the
/// page, but for some pages about a part of it.
fn install(file: &StdPath) -> Option<String> {
    let parts: Vec<_> = file.iter().filter_map(|part| part.to_str()).collect();
    let ["crates", name, _, page] = parts[..] else {
        return None;
    };
    let (dev, features) = match (name, page) {
        ("test", _) | ("artisan", "console-tests.md") => ("--dev ", "test"),
        ("http", "http-tests.md") => ("--dev ", "http,test"),
        ("http", "openapi.md") => ("", "swagger"),
        ("common", "http-client.md") => ("", "http-client"),
        ("database", _) => ("", "postgres"),
        ("vite", _) => ("", "http,vite"),
        // The `athenna` command is a program, and its first page says how to install it.
        ("cli", _) => return None,
        (name, _) if CORE.contains(&name) => return None,
        (name, _) => ("", name),
    };

    Some(format!(
        "cargo add {dev}athenna-framework --features {features}"
    ))
}

/// The summary under the title, which `cargo xtask guide` asks of every page.
fn summary(markdown: &str) -> String {
    markdown
        .split("\n\n")
        .find_map(|part| part.strip_prefix("> **TL;DR** "))
        .map(|text| text.replace("\n> ", " ").replace('`', ""))
        .unwrap_or_default()
}

fn read(path: &StdPath) -> Result<String> {
    Ok(File::new(path).load_sync()?.get_content_as_string_sync()?)
}

/// What `benchmarks/run.mjs` measured, for `llms.txt`. The home shows the same file.
fn measured() -> String {
    let results: Value = include_str!("../../../benchmarks/results.json")
        .parse()
        .unwrap_or_default();
    let mut text = format!(
        "\n## Measured\n\n\
         On {}, each application in a container with one core, {}. Outside of the \
         container, in development, after a change in a route, `cargo check` takes {} s and the \
         tests of the route {} s, with the dependencies already built. The method: \
         https://github.com/AthennaIO/Rust/tree/develop/benchmarks\n\n\
         Athenna ran as a new project runs in production, with all of this on: security headers, \
         a request id with its span for the logs, validation with the error of each field, limits \
         of time and size, and panics that become an answer 500. Off in every \
         application: the log of each request, sessions, login and database. Off in Athenna: the \
         limit of requests, which would refuse the load. The applications in Rust and in Go are \
         built with a profile of a short run (PGO), as /docs/deployment teaches: .NET and Java do \
         it while they run.\n\n\
         | Application | Start | Memory under load | Reads a second | Writes a second |\n\
         | --- | --- | --- | --- | --- |\n",
        results["machine"].as_str().unwrap_or_default(),
        results["date"].as_str().unwrap_or_default(),
        results["agent"]["check"],
        results["agent"]["test"],
    );

    let apps = results["apps"].as_array().into_iter().flatten();

    // A library is only a reference for who works on Athenna, as in the home.
    for app in apps.filter(|app| app["library"] != true) {
        text.push_str(&format!(
            "| {} {} ({}) | {} ms | {} MB | {} | {} |\n",
            app["name"].as_str().unwrap_or_default(),
            app["version"].as_str().unwrap_or_default(),
            app["language"].as_str().unwrap_or_default(),
            app["ready"],
            app["busy"],
            app["read"]["rate"],
            app["write"]["rate"],
        ));
    }

    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[athenna::test]
    fn the_commands_have_features_that_exist() {
        let manifest = read(&Path::pwd("../crates/athenna/Cargo.toml")).unwrap();
        let guide = Guide::load().unwrap();

        for command in guide.pages.iter().filter_map(|page| page.install.as_ref()) {
            let (_, features) = command.split_once("--features ").unwrap();

            for feature in features.split(',') {
                assert!(manifest.contains(&format!("\n{feature} = [")), "{command}");
            }
        }
    }

    #[athenna::test]
    fn the_agents_read_what_was_measured() {
        let text = super::measured();

        assert!(text.contains("| Athenna "), "{text}");
        assert!(!text.contains("null"), "{text}");
    }

    #[test]
    fn every_page_has_a_summary_for_the_agents() {
        let guide = Guide::load().unwrap();
        let llms = guide.llms();

        for page in &guide.pages {
            assert!(!page.description.is_empty(), "{}", page.file);
            assert!(llms.contains(&page.description), "{}", page.file);
        }
    }

    #[athenna::test]
    fn a_page_of_the_core_has_no_command() {
        let guide = Guide::load().unwrap();

        assert_eq!(guide.find("configuration").unwrap().install, None);
        assert_eq!(guide.find("project-map").unwrap().install, None);
        assert!(guide.find("cache").unwrap().markdown.starts_with(
            "# Cache\n\n```shell\ncargo add athenna-framework --features cache\n```\n\n> **TL;DR** "
        ));
    }
}
