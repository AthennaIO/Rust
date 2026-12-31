use athenna_common::Result;
use athenna_ioc::prelude::*;
use athenna_view::View;

use crate::tags::{ReactRefreshTag, ViteTag};
use crate::{Vite, program};

/// Gives `@vite()`, `@viteReactRefresh()` and `asset()` to every template, and stops the
/// program that renders React when the application stops. Nothing is read when the
/// application starts, so one without a frontend is not affected.
///
/// The boot of the application runs it. A project never uses it.
///
/// # Examples
///
/// ```
/// use athenna_config::Config;
/// use athenna_ioc::prelude::*;
/// use athenna_view::prelude::*;
/// use athenna_vite::ViteProvider;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> athenna_common::Result<()> {
/// Config::set("vite.manifest_file", "tests/fixtures/manifest.json")?;
/// ViteProvider.register().await?;
///
/// let html = View::render_raw("{{ asset('resources/app/logo.png') }}", ()).await?;
///
/// assert_eq!(html, "/public/assets/logo-Dk3Pq9Za.png");
/// # Ok(())
/// # }
/// ```
#[provider]
#[derive(Debug, Clone, Copy)]
pub struct ViteProvider;

impl Provider for ViteProvider {
    async fn register(&self) -> Result<()> {
        View::add_tag("vite", ViteTag);
        View::add_tag("viteReactRefresh", ReactRefreshTag);
        View::add_function("asset", |path: String| Vite::asset(&path));

        Ok(())
    }

    async fn boot(&self) -> Result<()> {
        #[cfg(feature = "http")]
        crate::http::boot()?;

        Ok(())
    }

    async fn shutdown(&self) -> Result<()> {
        program::stop().await;

        Ok(())
    }
}
