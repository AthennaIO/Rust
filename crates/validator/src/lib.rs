//! Validate and convert input data.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). A struct with
//! `#[derive(Validate)]` reads a JSON value field by field: the type of each field says
//! what it accepts, and `#[validate(...)]` adds the rules. Every problem is found at once,
//! with the path of its field, in a [`ValidationError`] with the status `422`.
//!
//! The same derive writes the JSON Schema of the struct, with schemars, so the
//! documentation of an API shows the rules it checks.
//!
//! ```
//! use athenna_common::prelude::*;
//! use athenna_validator::prelude::*;
//!
//! #[derive(Debug, Validate)]
//! pub struct CreateUser {
//!     #[validate(trim, min_length(2))]
//!     pub name: String,
//!
//!     #[validate(each(uuid), max_length(10))]
//!     pub tag_ids: Vec<String>,
//! }
//!
//! # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
//! let error = CreateUser::validate(json!({ "name": "A", "tag_ids": ["1"] })).await.unwrap_err();
//!
//! assert_eq!(error.details[0]["field"], "name");
//! assert_eq!(error.details[1]["field"], "tag_ids.0");
//! # Ok::<(), Exception>(())
//! # })?;
//! # Ok::<(), Exception>(())
//! ```

mod config;
mod context;
#[doc(hidden)]
pub mod dispatch;
mod error;
mod file;
mod input;
mod messages;
mod password;
#[doc(hidden)]
pub mod presence;
mod rule;
#[doc(hidden)]
pub mod rules;
#[doc(hidden)]
pub mod schema;
mod sometimes;
mod validate;

pub use athenna_validator_macros::{Schema, Validate};
pub use config::ValidatorConfig;
pub use error::{FieldError, ValidationError};
pub use password::Password;
pub use rule::{Field, ValidationRule};
pub use sometimes::Sometimes;
pub use validate::Validate;

/// The schemars crate, to write the schema of a type by hand or to read the schema of a
/// struct.
///
/// # Examples
///
/// ```
/// use athenna_validator::prelude::*;
/// use athenna_validator::schemars::schema_for;
///
/// #[derive(Validate)]
/// pub struct CreateTag {
///     pub name: String,
/// }
///
/// let schema = schema_for!(CreateTag);
///
/// assert_eq!(schema.get("required").unwrap(), &athenna_common::json!(["name"]));
/// ```
pub use schemars;

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{
        Field, FieldError, Password, Schema, Sometimes, Validate, ValidationError, ValidationRule,
        ValidatorConfig,
    };
}

/// Used by the code that the macros write. Do not use it: it changes without notice.
#[doc(hidden)]
pub mod __private {
    pub use crate::context::{Context, Object};
    pub use crate::dispatch::{self, Leaf};
    pub use crate::file::{File, Files};
    pub use crate::input::Input;
    pub use crate::rule::Field;
    pub use crate::{presence, rules, schema};
    pub use athenna_common::Value;
    pub use regex;
    pub use schemars;
    pub use serde_json;
}
