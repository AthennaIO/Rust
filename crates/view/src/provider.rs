use athenna_common::Result;
use athenna_ioc::prelude::*;

use crate::views;

/// Reads the configuration `view` when the application starts: mounts its disks, gives
/// its properties to every template and reads the files of its components. What the
/// application created before stays, unless the configuration has its name. A file of a
/// component that cannot be read stops the application there, and not in the middle of a
/// request.
///
/// The boot of the application runs it. A project never uses it.
///
/// # Examples
///
/// ```no_run
/// use athenna_ioc::prelude::*;
/// use athenna_view::ViewProvider;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// athenna_config::Config::set("view.components.button", "missing/button.edge").unwrap();
///
/// assert!(ViewProvider.register().await.is_err());
/// # }
/// ```
#[provider]
#[derive(Debug, Clone, Copy)]
pub struct ViewProvider;

impl Provider for ViewProvider {
    async fn register(&self) -> Result<()> {
        views::apply_config()?;
        Ok(())
    }
}
