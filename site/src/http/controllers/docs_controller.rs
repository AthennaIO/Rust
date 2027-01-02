use athenna::prelude::*;

use crate::http::answers::{missing, send};
use crate::services::{Guide, Pages};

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

fn wants_markdown(ctx: &Context) -> bool {
    ctx.request
        .header("accept")
        .is_some_and(|accept| accept.contains("text/markdown"))
}
