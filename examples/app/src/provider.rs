use athenna::prelude::*;

/// Writes when it boots and when it shuts down, so the tests see the order.
#[provider]
pub struct AppProvider;

impl Provider for AppProvider {
    async fn boot(&self) -> Result<()> {
        Log::info("AppProvider boot");

        Ok(())
    }

    async fn shutdown(&self) -> Result<()> {
        Log::info("AppProvider shutdown");

        Ok(())
    }
}
