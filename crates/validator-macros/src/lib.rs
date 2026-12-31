//! Macros of `athenna-validator`.
//!
//! Do not install this crate: `athenna-validator` already brings these macros. They
//! live here only because Rust requires macros to be in a crate of their own.

mod krate;
mod model;
mod rules;
mod schema;
mod validate;

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

/// Read a struct from JSON, check its rules and describe it with a JSON Schema.
///
/// The type of each field says what the field accepts: `String`, the numbers, `bool`,
/// an enum with `#[derive(Enum)]`, `Vec<T>`, `HashMap<String, T>`, `Value`, another
/// struct with `#[derive(Validate)]`, or any type that serde reads. `Option<T>` makes a
/// field optional. The rules go in `#[validate(...)]` and run in the order written.
///
/// The names of the fields in JSON are the names in Rust. Use `#[serde(rename_all =
/// "...")]` on the struct or `#[serde(rename = "...")]` on a field to change them.
/// The `///` of the struct and of its fields become the descriptions of the schema, and
/// `example = ...` in `#[validate(...)]` gives a field an example.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_validator::prelude::*;
///
/// /// A new user.
/// #[derive(Debug, Validate)]
/// pub struct CreateUser {
///     /// The name shown in the profile.
///     #[validate(trim, min_length(2), max_length(60), example = "Ana")]
///     pub name: String,
///
///     #[validate(email)]
///     pub email: String,
///
///     pub age: Option<u8>,
/// }
///
/// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
/// let user = CreateUser::validate(json!({ "name": " Ana ", "email": "ana@example.com" })).await?;
///
/// assert_eq!(user.name, "Ana");
/// assert_eq!(user.age, None);
/// # Ok::<(), Exception>(())
/// # })?;
/// # Ok::<(), Exception>(())
/// ```
///
/// A rule that does not fit its field does not compile:
///
/// ```compile_fail
/// use athenna_validator::prelude::*;
///
/// #[derive(Validate)]
/// pub struct Order {
///     #[validate(email)] // a number is not a text
///     pub total: u32,
/// }
/// ```
///
/// ```compile_fail
/// use athenna_validator::prelude::*;
///
/// #[derive(Validate)]
/// pub struct Invite {
///     #[validate(email)] // `each(email)` checks the items of a list
///     pub emails: Vec<String>,
/// }
/// ```
///
/// ```compile_fail
/// use athenna_validator::prelude::*;
///
/// #[derive(Validate)]
/// pub struct Profile {
///     #[validate(nullable)] // only an `Option` may be `null`
///     pub bio: String,
/// }
/// ```
///
/// ```compile_fail
/// use athenna_validator::prelude::*;
///
/// #[derive(Validate)]
/// pub struct Search {
///     #[validate(regex("[a-z"))] // the pattern is checked when the project compiles
///     pub query: String,
/// }
/// ```
///
/// ```compile_fail
/// use athenna_validator::prelude::*;
///
/// #[derive(Validate)]
/// pub struct Gallery {
///     #[validate(image)] // the rules of files take a file or a `Vec` of them
///     pub photos: std::collections::HashMap<String, String>,
/// }
/// ```
///
/// ```compile_fail
/// use athenna_validator::prelude::*;
///
/// #[derive(Validate)]
/// pub struct Avatar {
///     #[validate(image)] // a text is not a file
///     pub avatar: String,
/// }
/// ```
#[proc_macro_derive(Validate, attributes(validate, serde, schema))]
pub fn derive_validate(item: TokenStream) -> TokenStream {
    validate::derive(&parse_macro_input!(item as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Describe a struct with a JSON Schema, for the documentation of what an API returns.
///
/// It follows `rename`, `rename_all`, `skip`, `skip_serializing`,
/// `skip_serializing_if` and `flatten` of serde, so the schema says what `Serialize`
/// writes. The `///` become the descriptions, and `#[schema(example = ...)]` gives a
/// field an example.
///
/// # Examples
///
/// ```
/// use athenna_common::json;
/// use athenna_validator::prelude::*;
/// use athenna_validator::schemars::schema_for;
/// use serde::Serialize;
///
/// /// A user, as the API returns it.
/// #[derive(Serialize, Schema)]
/// pub struct User {
///     #[schema(example = "Ana")]
///     pub name: String,
///
///     #[serde(skip_serializing_if = "Option::is_none")]
///     pub age: Option<u8>,
/// }
///
/// let schema = schema_for!(User);
///
/// assert_eq!(schema.get("description"), Some(&json!("A user, as the API returns it.")));
/// assert_eq!(schema.get("required"), Some(&json!(["name"])));
/// ```
#[proc_macro_derive(Schema, attributes(schema, serde))]
pub fn derive_schema(item: TokenStream) -> TokenStream {
    schema::derive(&parse_macro_input!(item as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
