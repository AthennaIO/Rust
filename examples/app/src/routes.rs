use athenna::prelude::*;

/// The routes of HTTP.
#[routes]
pub fn http() {
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));

    // What the process received from `.env`.
    Route::get("/greeting", async |ctx: Context| {
        ctx.response
            .send(json!({ "greeting": std::env::var("GREETING").ok() }))
    });

    // A request that takes some time, as the shutdown waits for it.
    Route::get("/slow", async |ctx: Context| {
        let milliseconds: u64 = ctx.request.query("ms")?.unwrap_or(500);

        sleep(milliseconds.milliseconds()).await;

        ctx.response.send("done")
    });

    // A bug: the list is empty.
    Route::get("/orders/:id", async |ctx: Context| {
        let items: Vec<u32> = Vec::new();
        let first = items[0];

        ctx.response.send(json!({ "first": first }))
    });
}

/// The commands of `Artisan::route()`.
#[routes(console)]
pub fn console() {
    Artisan::route("hello", async |command| {
        command.logger.info("Hello from a route");

        Ok(())
    });
}
