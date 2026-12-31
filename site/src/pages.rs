use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use athenna::prelude::*;

use crate::config::SiteConfig;
use crate::guide::{Guide, SITE};
use crate::search::{Entry, Index};

/// The pages of the website, rendered now or by `docs:build`.
#[service]
pub struct Pages {
    index: OnceLock<Arc<Index>>,
}

impl Pages {
    /// While Vite runs, each request reads the guide again and renders its page.
    ///
    /// # Examples
    ///
    /// ```
    /// use site::Pages;
    ///
    /// assert!(!Pages::is_live());
    /// ```
    #[must_use]
    pub fn is_live() -> bool {
        Vite::server_url().is_some()
    }

    /// The folder that `docs:build` writes.
    ///
    /// # Examples
    ///
    /// ```
    /// use site::Pages;
    ///
    /// assert!(Pages::folder().ends_with("build/site"));
    /// ```
    #[must_use]
    pub fn folder() -> PathBuf {
        let folder = &Config::get::<SiteConfig>().folder;

        // `Path::pwd()` puts every path inside the folder of the application.
        if folder.is_absolute() {
            folder.clone()
        } else {
            Path::pwd(folder)
        }
    }

    /// The HTML of the home.
    ///
    /// # Errors
    ///
    /// When React cannot render it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use site::{Guide, Pages};
    ///
    /// # async fn page() -> athenna::prelude::Result<()> {
    /// let html = Pages::home(&Guide::load()?).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn home(guide: &Guide) -> Result<String> {
        let element = React::render(
            "home",
            [json!({
                "pages": guide.pages.len(),
                "examples": guide.examples,
                "index": kilobytes(guide.llms().len()),
                "page": kilobytes(guide.llms_full().len() / guide.pages.len().max(1)),
            })],
        )
        .await?;

        View::render(
            "page",
            json!({
                "element": element,
                "entry": "home",
                "title": "Athenna: one framework for everything you and your agents build",
                "description": "APIs, sites, command line tools, serverless functions and more on one Rust foundation, documented for people and for coding agents.",
                "url": format!("{SITE}/"),
                "markdown": "/llms.txt",
                "site": SITE,
                "data": data(json!({
                    "@context": "https://schema.org",
                    "@type": "SoftwareSourceCode",
                    "name": "Athenna",
                    "url": SITE,
                    "codeRepository": "https://github.com/AthennaIO/Rust",
                    "programmingLanguage": "Rust",
                    "license": "https://opensource.org/license/mit",
                })),
            }),
        )
        .await
        .map_err(Into::into)
    }

    /// The HTML of a page of the guide, or `None` when there is no page with that name.
    ///
    /// # Errors
    ///
    /// When React cannot render it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use site::{Guide, Pages};
    ///
    /// # async fn page() -> athenna::prelude::Result<()> {
    /// let html = Pages::docs(&Guide::load()?, "routing").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn docs(guide: &Guide, slug: &str) -> Result<Option<String>> {
        let Some(page) = guide.find(slug) else {
            return Ok(None);
        };
        let menu: Vec<_> = guide
            .pages
            .iter()
            .map(|page| {
                json!({
                    "slug": page.slug,
                    "title": page.title,
                    "group": page.group,
                    "file": page.file,
                })
            })
            .collect();
        let element = React::render(
            "docs",
            [json!({ "page": page, "menu": menu, "version": guide.version })],
        )
        .await?;
        let url = format!("{SITE}/docs/{slug}");
        let html = View::render(
            "page",
            json!({
                "element": element,
                "entry": "docs",
                "title": format!("{} - Athenna", page.title),
                "description": page.description,
                "url": url,
                "markdown": format!("/docs/{slug}.md"),
                "site": SITE,
                "data": data(json!({
                    "@context": "https://schema.org",
                    "@type": "TechArticle",
                    "headline": page.title,
                    "description": page.description,
                    "articleSection": page.group,
                    "url": url,
                    "isPartOf": { "@type": "WebSite", "name": "Athenna", "url": SITE },
                })),
            }),
        )
        .await?;

        Ok(Some(html))
    }

    /// The HTML for an address that does not exist.
    ///
    /// # Errors
    ///
    /// When React cannot render it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use site::Pages;
    ///
    /// # async fn page() -> athenna::prelude::Result<()> {
    /// let html = Pages::missing().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn missing() -> Result<String> {
        let element = React::render("missing", ()).await?;

        View::render(
            "page",
            json!({
                "element": element,
                "entry": "docs",
                "title": "Page not found - Athenna",
                "description": "There is no page in this address.",
                "url": null,
                "markdown": "/llms.txt",
                "site": SITE,
                "data": null,
            }),
        )
        .await
        .map_err(Into::into)
    }

    /// The search, read once. While Vite runs, it reads the guide each time.
    ///
    /// # Errors
    ///
    /// When `docs:build` did not run.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna::prelude::*;
    /// use site::Pages;
    ///
    /// let found = Ioc::get::<Pages>().search()?.find("cache");
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn search(&self) -> Result<Arc<Index>> {
        if Self::is_live() {
            return Ok(Arc::new(Index::new(Guide::load()?.entries())));
        }

        if let Some(index) = self.index.get() {
            return Ok(index.clone());
        }

        let entries: Vec<Entry> = File::new(Self::folder().join("search.json"))
            .load_sync()?
            .get_content_as_json_sync()?;

        Ok(self
            .index
            .get_or_init(|| Arc::new(Index::new(entries)))
            .clone())
    }
}

/// A size in KB, rounded up.
fn kilobytes(bytes: usize) -> usize {
    bytes.div_ceil(1000)
}

/// JSON inside a `<script>`: a `<` could close it.
fn data(value: impl serde::Serialize) -> String {
    json!(value).to_string().replace('<', "\\u003c")
}
