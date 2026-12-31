//! The macros of [athenna-test](https://crates.io/crates/athenna-test).
//!
//! Do not install this crate alone: `athenna-test` brings it.

mod krate;
mod library;
mod test;

use proc_macro::TokenStream;

/// A test of an Athenna application. Write it `#[athenna::test]`.
///
/// It may be `async`, and may return a `Result`: an error fails the test. Before the
/// test, it sets `APP_ENV` to `test` and reads `.env.test`. In the test, `assert_eq!` and
/// `assert_ne!` show what is different, in colors.
///
/// | Option | What it does |
/// | --- | --- |
/// | `setup = function` | Runs the `async fn` before the test. The test may receive what it returns, as its first argument |
/// | `timeout = duration` | Fails the test when it takes longer |
/// | `http`, `console`, `cron`, `worker` | Starts the application before the setup, without listening: the configuration, the routes and its providers, which shut down after the test. It needs `athenna-core` |
/// | `database = copy` | Gives the test a copy of the database of `.env.test`, with real connections and commits, before the setup and the application. It needs the feature `testing` of `athenna-database` |
///
/// With the feature `testing` of `athenna-database`, the queries of a test run in one
/// transaction of the test process, which is never committed, so nothing stays after it. A
/// command or a server that the test starts in another process cannot see it: give that
/// test `database = copy`.
///
/// Without an application, nothing of the application starts: it is a unit test. In a test of
/// `tests/`, it also names the library of the package, `src/lib.rs`, so its commands,
/// sections, providers and routes are in the test.
/// `#[case(...)]` runs the test once for each case, with the values as its arguments.
/// The cases are `name::case_1`, `name::case_2` and so on, so a test with
/// cases is written in a module, not inside a function. `#[ignore]` and `#[should_panic]`
/// work as in any Rust test.
///
/// An `async` test runs in a runtime of its own, and a test that is not runs without one.
///
/// Outside of `cargo test`, as in an example of the docs, the test is a function that may be
/// called.
///
/// # Examples
///
/// ```rust standalone_crate
/// use std::time::Duration;
///
/// async fn company() -> String {
///     "Lima".to_string()
/// }
///
/// #[athenna_test::test]
/// async fn adds() {
///     assert_eq!(1 + 1, 2);
/// }
///
/// #[athenna_test::test(setup = company, timeout = Duration::from_secs(30))]
/// async fn receives_the_setup(company: String) {
///     assert_eq!(company, "Lima");
/// }
///
/// #[athenna_test::test]
/// #[case(2, 4)]
/// #[case(3, 6)]
/// fn doubles(value: u32, expected: u32) {
///     assert_eq!(value * 2, expected);
/// }
/// # fn main() {
/// #     adds();
/// #     receives_the_setup();
/// #     doubles::case_1();
/// #     doubles::case_2();
/// # }
/// ```
#[proc_macro_attribute]
pub fn test(attribute: TokenStream, item: TokenStream) -> TokenStream {
    test::expand(attribute.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
