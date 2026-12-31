//! Serve frontends built with Vite.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io).
//!
//! | Item | What it does |
//! | --- | --- |
//! | `@vite(['resources/app/app.tsx'])` | The scripts and the styles of the entrypoints, in a template |
//! | `@viteReactRefresh()` | Keep the state of the React components while you edit them |
//! | `asset('resources/app/logo.png')` | The URL of a file of the frontend, in a template |
//! | [`Vite`] | The same, in Rust |
//! | [`React`] | Render React in the server |
//! | [`ViteConfig`] | The configuration, in the section `vite` |
//!
//! While you develop, the Vite server runs beside the application, with `npx vite`, and
//! writes its URL in `public/hot`. When that file exists the tags point to the Vite server,
//! and without it they point to the files of `npx vite build`.
//!
//! # Examples
//!
//! ```
//! use athenna_config::prelude::*;
//! use athenna_vite::prelude::*;
//!
//! Config::set("vite.manifest_file", "tests/fixtures/manifest.json")?;
//!
//! assert_eq!(Vite::asset("resources/app/logo.png")?, "/public/assets/logo-Dk3Pq9Za.png");
//! # Ok::<(), athenna_common::Exception>(())
//! ```

#![cfg_attr(docsrs, feature(doc_cfg))]

mod config;
mod error;
mod hot;
mod html;
#[cfg(feature = "http")]
mod http;
mod manifest;
mod program;
mod provider;
mod react;
mod tags;
mod vite;

pub use config::{ViteConfig, ViteSsr};
pub use error::ViteError;
pub use manifest::ViteChunk;
pub use provider::ViteProvider;
pub use react::React;
pub use vite::{Vite, ViteAsset};

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{React, Vite, ViteAsset, ViteChunk, ViteConfig, ViteError, ViteSsr};
}
