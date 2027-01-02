use athenna::prelude::*;

use crate::http::answers::{missing, send};
use crate::services::{Guide, Pages, ROBOTS};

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
            _ => ctx.response.send(ROBOTS),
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
