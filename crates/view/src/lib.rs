//! Render HTML templates.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). [`View`] renders
//! templates of [Edge](https://edgejs.dev), the `.edge` files of `resources/views`, with
//! data of Rust. `{{ }}` escapes HTML and `{{{ }}}` does not. The expressions of a template
//! are the part of JavaScript that fits in a template, run by an interpreter of this crate:
//! a template only reaches its data, the properties and the functions of the application.
//!
//! ```
//! use athenna_view::prelude::*;
//! use serde_json::json;
//!
//! View::create_template("docs.lib.greeting", "@if(user)\n  Hello, {{ user.name }}!\n@end");
//!
//! let html = View::render("docs.lib.greeting", json!({ "user": { "name": "Ana" } })).sync()?;
//!
//! assert_eq!(html, "  Hello, Ana!");
//! # Ok::<(), athenna_view::ViewError>(())
//! ```

mod config;
mod engine;
mod error;
mod function;
mod lexer;
mod provider;
mod safe;
mod tag;
mod template;
mod view;
mod views;
mod wait;

pub use config::ViewConfig;
pub use error::{SafeTemplateReason, ViewError};
pub use function::{Function, Html, Output};
pub use provider::ViewProvider;
pub use tag::{AsyncTag, IntoTag, Tag, TagCall};
pub use view::{Render, RenderFuture, View};

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{AsyncTag, Html, Render, Tag, TagCall, View, ViewConfig, ViewError};
}
