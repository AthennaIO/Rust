//! The macros of [athenna-artisan](https://crates.io/crates/athenna-artisan). Install
//! `athenna-artisan` instead: it brings them.

mod command;
mod krate;

use proc_macro::TokenStream;

/// Make a struct a command of `artisan`, with its name.
///
/// The `///` of the struct is the description of the command. Its fields are:
///
/// | Field | Receives |
/// | --- | --- |
/// | `#[argument]` | An argument, in the order of the fields |
/// | `#[opt]` | An option, as `--dry-run` for the field `dry_run` |
/// | `Inject<T>` | The service `T` |
/// | `#[value("key")]` | One value of the configuration |
/// | Anything else | Its `Default` |
///
/// The type of an argument or an option says how it is read: `String` is required,
/// `Option<String>` may be missing, `Vec<String>` takes many values, `bool` is a flag, and
/// numbers and enums with `#[derive(Enum)]` are checked. `#[argument(default = "x")]` and
/// `#[opt(short = 'r', name = "other", default = 10)]` change them.
///
/// After the name, `load_app` runs the providers before the command, `stay_alive` keeps the
/// application running after it until Ctrl+C, `env = "test"` sets `APP_ENV` when nothing
/// else did, and `development` leaves the command out of a release build.
///
/// It also gives the struct `self.logger`, and a `Default` that fills every field, so the
/// struct must not derive `Default` too. A type of the project in an argument or an option
/// needs `Default`, as an enum with `#[derive(Default)]` and `#[default]` on a variant.
///
/// A short option has one letter. Two letters do not compile:
///
/// ```compile_fail
/// use athenna_artisan::prelude::*;
/// use athenna_common::prelude::*;
///
/// /// Make something.
/// #[command("make:thing")]
/// struct MakeThing {
///     /// Write over the file.
///     #[opt(short = "am")]
///     force: bool,
/// }
///
/// impl Command for MakeThing {
///     async fn handle(&mut self) -> Result<()> {
///         Ok(())
///     }
/// }
/// ```
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::prelude::*;
/// use athenna_common::prelude::*;
///
/// /// Greet somebody.
/// #[command("greet")]
/// struct Greet {
///     /// Who to greet.
///     #[argument]
///     name: String,
///
///     /// Write it in capital letters.
///     #[opt(short = 'l')]
///     loud: bool,
/// }
///
/// impl Command for Greet {
///     async fn handle(&mut self) -> Result<()> {
///         let text = format!("Hello, {}!", self.name);
///
///         self.logger.success(if self.loud { text.to_uppercase() } else { text });
///
///         Ok(())
///     }
/// }
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<()> {
/// Artisan::call("greet Ana --loud").await?;
/// # Ok(())
/// # }
/// ```
#[proc_macro_attribute]
pub fn command(attribute: TokenStream, item: TokenStream) -> TokenStream {
    command::expand(attribute.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
