//! The website of Athenna. The pages of the guide come from the folder `guide` of each
//! crate. While Vite runs, each request renders its page. In production the pages are the
//! files that `docs:build` wrote.

mod config;
mod console;
mod http;
mod routes;
mod services;

pub use config::SiteConfig;
pub use console::commands::DocsBuild;
pub use http::controllers::{DocsController, SearchController, SiteController};
pub use routes::http;
pub use services::{Entry, Found, Guide, Heading, Index, Page, Pages};
