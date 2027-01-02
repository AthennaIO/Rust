use athenna::prelude::*;

/// The commands of `Artisan::route()`.
#[routes(console)]
pub fn console() {
    Artisan::route("hello", async |command| {
        command.logger.info("Hello from a route");

        Ok(())
    });
}
