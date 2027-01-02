//! Macros of `athenna-database`.
//!
//! Do not install this crate: `athenna-database` already brings these macros. They live here
//! only because Rust requires macros to be in a crate of their own.

mod krate;
mod model;
mod parse;
#[cfg(test)]
mod tests;

use proc_macro::TokenStream;

/// Make a struct a model: its values are the rows of a table.
///
/// Every field is a column. The table is the name of the struct in snake case and plural,
/// as `users` for `User`, and the queries run on the default connection; `#[model(table =
/// "people", connection = "archive")]` changes them. The key is the field `id`, or the
/// field with `#[key]`, of `i64`, `i32`, `i16`, `String` or `Uuid`; `#[column("is_admin")]`
/// gives a field a column of another name.
///
/// It derives `Clone`, `Debug` and `Serialize`, unless a `#[derive]` below it has them: write
/// `#[model]` first. It writes:
///
/// - a typed constant for each column, as `User::age`, for conditions that fail to compile
///   when the value is not of the type of the column: `User::age.ge(18)`;
/// - `User::query()`, the query of the rows, whose reads return models;
/// - `find`, `find_or_fail`, `find_or`, `find_many`, `exists`, `pluck` and `pluck_many`,
///   each taking a key, as `User::find(7)`, or a condition, as
///   `User::find(User::email.eq(email))`.
///
/// A field can't have the name of one of these functions, or of the writes: keep the column
/// with `#[column("query")]` on a field of another name.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
///
/// #[model]
/// pub struct User {
///     pub id: i64,
///     pub name: String,
///     pub age: i32,
///     #[column("is_admin")]
///     pub admin: bool,
///     pub bio: Option<String>,
/// }
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let ana = User::find_or_fail(7).await?;
/// let adults = User::query()
///     .filter(User::age.ge(18) & User::bio.is_not_null())
///     .order_by(User::name)
///     .find_many()
///     .await?;
/// let admins = User::pluck_many(User::name, User::admin.eq(true)).await?;
/// # Ok(())
/// # }
/// ```
///
/// A field with the name of a function, or a model without a key, does not compile:
///
/// ```compile_fail
/// use athenna_database::prelude::*;
///
/// #[model]
/// pub struct Post {
///     pub id: i64,
///     pub query: String, // `#[column("query")] pub search: String` compiles
/// }
/// ```
///
/// ```compile_fail
/// use athenna_database::prelude::*;
///
/// #[model]
/// pub struct Page {
///     pub slug: String, // `#[key] pub slug: String` compiles
///     pub title: String,
/// }
/// ```
#[proc_macro_attribute]
pub fn model(args: TokenStream, item: TokenStream) -> TokenStream {
    model::expand(args.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
