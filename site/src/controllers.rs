use athenna::prelude::*;

use crate::guide::Guide;
use crate::pages::Pages;

/// The home and the files for robots and agents.
#[controller]
pub struct SiteController;

impl SiteController {
    /// `GET /`
    ///
    /// # Errors
    ///
    /// When the page cannot be rendered or read.
    pub async fn home(&self, ctx: Context) -> Result<Response> {
        if Pages::is_live() {
            return ctx.response.html(Pages::home(&Guide::load()?).await?);
        }

        send(&ctx, "index.html").await
    }

    /// `GET /llms.txt` and the other files of the root.
    ///
    /// # Errors
    ///
    /// When the file cannot be read.
    pub async fn file(&self, ctx: Context) -> Result<Response> {
        let name = ctx.request.base_url().trim_start_matches('/').to_string();

        if !Pages::is_live() {
            return send(&ctx, &name).await;
        }

        let guide = Guide::load()?;

        match name.as_str() {
            "llms.txt" => ctx.response.send(guide.llms()),
            "llms-full.txt" => ctx.response.send(guide.llms_full()),
            "sitemap.xml" => ctx.response.send_bytes(guide.sitemap(), "application/xml"),
            _ => ctx.response.send(crate::build::ROBOTS),
        }
    }

    /// Every address that does not exist.
    ///
    /// # Errors
    ///
    /// When the page cannot be rendered or read.
    pub async fn missing(&self, ctx: Context) -> Result<Response> {
        missing(&ctx).await
    }
}

/// The pages of the guide.
#[controller]
pub struct DocsController;

impl DocsController {
    /// `GET /docs`: the first page of the guide.
    ///
    /// # Errors
    ///
    /// Never.
    pub async fn index(&self, ctx: Context) -> Result<Response> {
        ctx.response.redirect_to("/docs/installation")
    }

    /// `GET /docs/routing` for people and `GET /docs/routing.md` for agents. An agent may also
    /// ask the first one with `Accept: text/markdown`.
    ///
    /// # Errors
    ///
    /// When the page cannot be rendered or read.
    pub async fn show(&self, ctx: Context) -> Result<Response> {
        let name: String = ctx.request.param("page")?;
        let (slug, is_file) = match name.strip_suffix(".md") {
            Some(slug) => (slug, true),
            None => (name.as_str(), false),
        };
        let is_markdown = is_file || wants_markdown(&ctx);

        if !is_file {
            ctx.response.header("vary", "Accept");
        }

        if !Pages::is_live() {
            let extension = if is_markdown { "md" } else { "html" };
            let file = format!("docs/{slug}.{extension}");

            // The name comes from the address, so only a name of the guide is a file.
            let is_name = slug
                .chars()
                .all(|char| char.is_ascii_alphanumeric() || char == '-');

            if !is_name || !File::exists(Pages::folder().join(&file)).await {
                return missing(&ctx).await;
            }

            return send(&ctx, &file).await;
        }

        let guide = Guide::load()?;

        if is_markdown {
            return match guide.find(slug) {
                Some(page) => ctx
                    .response
                    .send_bytes(page.markdown.clone(), "text/markdown; charset=utf-8"),
                None => missing(&ctx).await,
            };
        }

        match Pages::docs(&guide, slug).await? {
            Some(html) => ctx.response.html(html),
            None => missing(&ctx).await,
        }
    }
}

/// The search, for the page and for agents.
#[controller]
pub struct SearchController {
    pages: Inject<Pages>,
}

impl SearchController {
    /// `GET /search?q=route+groups`
    ///
    /// # Errors
    ///
    /// When the guide cannot be read.
    pub async fn index(&self, ctx: Context) -> Result<Response> {
        let query: String = ctx.request.query("q")?.unwrap_or_default();
        // A longer text is not a search.
        let query: String = query.chars().take(200).collect();
        let results = self.pages.search()?.find(&query);

        ctx.response
            .header("cache-control", "public, max-age=300")
            .send(json!({ "query": query, "results": results }))
    }
}

fn wants_markdown(ctx: &Context) -> bool {
    ctx.request
        .header("accept")
        .is_some_and(|accept| accept.contains("text/markdown"))
}

/// A page names the files of its own build, so a browser must not keep an old one.
async fn send(ctx: &Context, file: &str) -> Result<Response> {
    ctx.response
        .header("cache-control", "public, max-age=0, must-revalidate");
    ctx.response.send_file(file).root(Pages::folder()).await
}

async fn missing(ctx: &Context) -> Result<Response> {
    let accepts_html = ctx
        .request
        .header("accept")
        .is_some_and(|accept| accept.contains("text/html"));

    if !accepts_html {
        return Err(NotFoundException::new("There is no page in this address.")
            .help("Every page of the guide is in /llms.txt."));
    }

    let html = if Pages::is_live() {
        Pages::missing().await?
    } else {
        File::new(Pages::folder().join("404.html"))
            .load()
            .await?
            .get_content_as_string()
            .await?
    };

    ctx.response.status(404).html(html)
}
