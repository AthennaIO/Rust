//! The website of Athenna. The pages of the guide come from the folder `guide` of each
//! crate. While Vite runs, each request renders its page. In production the pages are the
//! files that `docs:build` wrote.

mod build;
mod config;
mod controllers;
mod guide;
mod markdown;
mod pages;
mod routes;
mod search;

pub use build::DocsBuild;
pub use config::SiteConfig;
pub use controllers::{DocsController, SearchController, SiteController};
pub use guide::{Guide, Heading, Page};
pub use pages::Pages;
pub use routes::http;
pub use search::{Entry, Found, Index};
