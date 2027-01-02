use athenna::prelude::*;

use crate::http::controllers::{DocsController, SearchController, SiteController};

/// The routes of the website.
#[routes]
pub fn http() {
    Route::get("/", SiteController::home);
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
    Route::get("/search", SearchController::index);

    for file in ["llms.txt", "llms-full.txt", "sitemap.xml", "robots.txt"] {
        Route::get(&format!("/{file}"), SiteController::file);
    }

    Route::get("/docs", DocsController::index);
    Route::get("/docs/:page", DocsController::show);
    Route::fallback(SiteController::missing);
}
