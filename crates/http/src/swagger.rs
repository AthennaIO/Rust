//! Swagger UI and the OpenAPI document, at `http.swagger.route_prefix`.

use athenna_common::Result;
use athenna_config::Config;
use bytes::Bytes;

use crate::config::HttpConfig;
use crate::context::Context;
use crate::exceptions::NotFoundException;
use crate::handler::{Erased, erase};
use crate::openapi;
use crate::response::Response;

/// The policy of the page and its files, with `http.swagger.static_csp`. The page has no
/// script of its own, so no hash is needed.
const CSP: &str = "default-src 'self'; base-uri 'self'; font-src 'self' https: data:; frame-ancestors 'self'; img-src 'self' data: validator.swagger.io; object-src 'none'; script-src 'self'; script-src-attr 'none'; style-src 'self' https:; upgrade-insecure-requests;";

/// The files of the page, by name, with their type.
const FILES: [(&str, &str, &[u8]); 9] = [
    (
        "swagger-ui-bundle.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../assets/swagger-ui/swagger-ui-bundle.js"),
    ),
    (
        "swagger-ui-standalone-preset.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../assets/swagger-ui/swagger-ui-standalone-preset.js"),
    ),
    (
        "swagger-initializer.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../assets/swagger-ui/swagger-initializer.js"),
    ),
    (
        "swagger-ui.css",
        "text/css; charset=utf-8",
        include_bytes!("../assets/swagger-ui/swagger-ui.css"),
    ),
    (
        "index.css",
        "text/css; charset=utf-8",
        include_bytes!("../assets/swagger-ui/index.css"),
    ),
    (
        "oauth2-redirect.html",
        "text/html; charset=utf-8",
        include_bytes!("../assets/swagger-ui/oauth2-redirect.html"),
    ),
    (
        "oauth2-redirect.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../assets/swagger-ui/oauth2-redirect.js"),
    ),
    (
        "favicon-32x32.png",
        "image/png",
        include_bytes!("../assets/swagger-ui/favicon-32x32.png"),
    ),
    (
        "favicon-16x16.png",
        "image/png",
        include_bytes!("../assets/swagger-ui/favicon-16x16.png"),
    ),
];

/// The path of the page, as `/docs`, when Swagger UI is on.
pub(crate) fn prefix() -> Option<String> {
    let config = Config::get::<HttpConfig>();

    if !config.swagger.enabled {
        return None;
    }

    Some(format!(
        "/{}",
        config.swagger.route_prefix.trim_matches('/')
    ))
}

/// The routes of Swagger UI under a path.
pub(crate) fn routes(prefix: &str) -> Vec<(String, Erased)> {
    let base = prefix.trim_end_matches('/');

    #[cfg_attr(not(feature = "yaml"), allow(unused_mut))]
    let mut routes = vec![
        (prefix.to_string(), erase(page)),
        (format!("{base}/json"), erase(json)),
        (format!("{base}/static/:file"), erase(file)),
    ];

    #[cfg(feature = "yaml")]
    routes.push((format!("{base}/yaml"), erase(yaml)));

    routes
}

/// The answer of Swagger UI, with its policy of content.
fn secured(ctx: &Context) -> &Response {
    if Config::get::<HttpConfig>().swagger.static_csp {
        ctx.response.header("Content-Security-Policy", CSP);
    }

    &ctx.response
}

/// The page, that loads the files and the document from its own path.
async fn page(ctx: Context) -> Result<Response> {
    let base = prefix().unwrap_or_default();
    let base = escape(base.trim_end_matches('/'));
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
  <head>
    <meta charset="UTF-8">
    <title>Swagger UI</title>
    <link rel="stylesheet" type="text/css" href="{base}/static/swagger-ui.css">
    <link rel="stylesheet" type="text/css" href="{base}/static/index.css">
    <link rel="icon" type="image/png" href="{base}/static/favicon-32x32.png" sizes="32x32">
    <link rel="icon" type="image/png" href="{base}/static/favicon-16x16.png" sizes="16x16">
  </head>
  <body>
    <div id="swagger-ui" data-url="{base}/json" data-redirect="{base}/static/oauth2-redirect.html"></div>
    <script src="{base}/static/swagger-ui-bundle.js" charset="UTF-8"></script>
    <script src="{base}/static/swagger-ui-standalone-preset.js" charset="UTF-8"></script>
    <script src="{base}/static/swagger-initializer.js" charset="UTF-8"></script>
  </body>
</html>
"#
    );

    secured(&ctx).html(html)
}

/// The OpenAPI document, in JSON.
async fn json(ctx: Context) -> Result<Response> {
    let document = serde_json::to_vec(&*openapi::cached())?;

    secured(&ctx).send_bytes(document, "application/json; charset=utf-8")
}

/// The OpenAPI document, in YAML.
#[cfg(feature = "yaml")]
async fn yaml(ctx: Context) -> Result<Response> {
    let document = athenna_common::Parser::object_to_yaml_string(&*openapi::cached())?;

    secured(&ctx).send_bytes(document, "application/x-yaml")
}

/// A file of the page.
async fn file(ctx: Context) -> Result<Response> {
    let name: String = ctx.request.param("file")?;
    let Some((_, kind, bytes)) = FILES.iter().find(|(file, _, _)| *file == name) else {
        return Err(NotFoundException::new(format!(
            "Route {}:{} not found",
            ctx.request.method(),
            ctx.request.original_url()
        )));
    };

    secured(&ctx)
        .header("Cache-Control", "public, max-age=3600")
        .send_bytes(Bytes::from_static(bytes), kind)
}

/// A text inside an attribute of HTML.
fn escape(text: &str) -> String {
    text.chars()
        .map(|char| match char {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&#39;".to_string(),
            other => other.to_string(),
        })
        .collect()
}
