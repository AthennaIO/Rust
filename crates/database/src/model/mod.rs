//! Models: structs whose values are rows of a table, with [`#[model]`](macro@crate::model).

mod column;
mod compare;
mod options;
mod pages;
mod query;
mod read;

pub use column::ModelColumn;
pub use compare::{Comparable, ComparableList, KeyOf, Lookup, LookupMany, Text};
pub use query::ModelQueryBuilder;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{DatabaseError, Record};

/// A struct whose values are rows of a table. [`#[model]`](macro@crate::model) implements it, with
/// the table, the connection, the key and a typed constant for each column, as `User::age`.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
///
/// #[model] // the table `users`, the default connection, the key `id`
/// pub struct User {
///     pub id: i64,
///     pub name: String,
///     pub age: i32,
/// }
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let adults = User::query().filter(User::age.ge(18)).find_many().await?;
/// # Ok(())
/// # }
/// ```
pub trait Model: Clone + Send + Sync + Sized + 'static {
    /// The type of the key: `i64`, `i32` or `i16` for a key that the database makes, or a
    /// `String` or a `Uuid`. `find()` and the other functions take these types.
    type Key: Serialize + DeserializeOwned + Send + Sync + 'static;

    /// Where the rows are and what they have. Written by `#[model]`.
    #[doc(hidden)]
    const META: Meta;

    /// The model of a row that has the columns of [`Meta::columns`]. Written by `#[model]`.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Decode`] when a column is not there or its value does not convert.
    #[doc(hidden)]
    fn from_record(record: Record) -> Result<Self, DatabaseError>;
}

/// Where the rows of a model are and what they have. Written by `#[model]`.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct Meta {
    /// The name of the struct, for the errors.
    pub name: &'static str,
    /// The table, as `users`.
    pub table: &'static str,
    /// The connection, or `default`.
    pub connection: &'static str,
    /// The column of the key.
    pub key: &'static str,
    /// Each column with its table, as `users.email`, in the order of the fields.
    pub columns: &'static [&'static str],
}

impl Meta {
    /// The column of the key, with its table.
    pub(crate) fn qualified_key(&self) -> String {
        format!("{}.{}", self.table, self.key)
    }
}

/// The models of the rows, for pages and chunks.
fn hydrate<M: Model>(rows: Vec<Record>) -> Result<Vec<M>, DatabaseError> {
    rows.into_iter().map(load).collect()
}

/// The model of a row. A key is never `NULL` in its table, so a row without one came from
/// a right or full join, with no row of the model.
fn load<M: Model>(record: Record) -> Result<M, DatabaseError> {
    if record
        .value(M::META.key)
        .is_some_and(serde_json::Value::is_null)
    {
        return Err(DatabaseError::Decode {
            reason: format!(
                "a row of the join has no {}: count or pluck the rows of a right join",
                M::META.name
            ),
        });
    }

    M::from_record(record)
}
