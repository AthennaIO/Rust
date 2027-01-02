//! The answers that more than one controller gives.

use athenna::prelude::*;

use crate::services::Pages;

/// A page names the files of its own build, so a browser must not keep an old one.
pub(crate) async fn send(ctx: &Context, file: &str) -> Result<Response> {
    ctx.response
        .header("cache-control", "public, max-age=0, must-revalidate");
    ctx.response.send_file(file).root(Pages::folder()).await
}

pub(crate) async fn missing(ctx: &Context) -> Result<Response> {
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
