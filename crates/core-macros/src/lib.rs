//! The macros of `athenna-core`. Install `athenna-core`, which brings them.

mod entry;
mod krate;
mod library;
mod routes;

use proc_macro::TokenStream;
use syn::{ItemFn, parse_macro_input};

/// Start an application: the `main` of a project.
///
/// Before the runtime starts, it finds the command of the arguments and its `APP_ENV`,
/// reads `.env` and gives its variables to the process, so libraries such as the SDK of AWS
/// see them. Then it starts a runtime of Tokio with a thread for each core, runs the
/// function, and exits with its code. An error that stops the application is written with
/// `Log::fatal()` and exits with 1.
///
/// It also names the library of the package, `src/lib.rs`, so Rust keeps its commands,
/// sections, providers and routes in the program, even when `main` uses nothing of it.
///
/// `env_path = "config/.env"` reads that file instead of the `.env` of `APP_ENV`, from the
/// folder of the project when the path is relative. Its variables go to the process too, and
/// a file that does not exist stops the program with `E_ENV_FILE`. The tests keep reading
/// `.env.test`.
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
/// use athenna_core::prelude::*;
///
/// #[athenna_core::main]
/// async fn main() -> Result<()> {
///     Ignite::new().console().await
/// }
/// ```
///
/// With another `.env` file:
///
/// ```no_run
/// # use athenna_common::prelude::*;
/// # use athenna_core::prelude::*;
/// #[athenna_core::main(env_path = "config/.env")]
/// async fn main() -> Result<()> {
///     Ignite::new().console().await
/// }
/// ```
#[proc_macro_attribute]
pub fn main(attribute: TokenStream, item: TokenStream) -> TokenStream {
    let item = parse_macro_input!(item as ItemFn);

    entry::expand(attribute.into(), item)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Write the routes of the application in a function, which the boot calls: `#[routes]`
/// for the routes of HTTP, as `src/routes/http.rs`, and `#[routes(console)]` for the
/// commands of `Artisan::route()`, as `src/routes/console.rs`.
///
/// The routes of HTTP are registered when any application starts, so a command finds them
/// too, as `route:list` and `Route::url()`. The ones of the console are registered before
/// the arguments are read.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_core::prelude::*;
/// use athenna_http::prelude::*;
///
/// #[routes]
/// pub fn http() {
///     Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
/// }
/// ```
#[proc_macro_attribute]
pub fn routes(attribute: TokenStream, item: TokenStream) -> TokenStream {
    let item = parse_macro_input!(item as ItemFn);

    routes::expand(attribute.into(), item)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
