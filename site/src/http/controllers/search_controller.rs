use athenna::prelude::*;

use crate::services::Pages;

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
