//! What the typed columns compare with, and what `find()` takes: the checks that make
//! `User::age.ge("18")` and `User::find("7")` fail to compile.

use serde::Serialize;
use uuid::Uuid;

use super::{Model, ModelColumn};
use crate::{Column, Condition, Operand, QueryBuilder, RawExpr};

/// A value that a column of `T` compares with: a `T`, a `T` for a column of `Option<T>`, a
/// text for a column of `String`, another column of the same type, a [`col()`](crate::col),
/// a subquery or [`raw()`](crate::raw). Methods take `impl Comparable<T>`, so it is never
/// written by hand.
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
///
/// #[model]
/// pub struct User {
///     pub id: i64,
///     pub name: String,
///     pub nickname: Option<String>,
/// }
///
/// let ana = User::name.eq("Ana");
/// let same = User::nickname.eq(User::name);
/// ```
#[diagnostic::on_unimplemented(
    message = "a column of `{T}` can't compare with a `{Self}`",
    label = "expected a `{T}`, a column of the same type, a subquery or `raw()`"
)]
pub trait Comparable<T> {
    /// The value in the query.
    #[doc(hidden)]
    fn into_operand(self) -> Operand;
}

impl<T: Serialize> Comparable<T> for T {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

impl<T: Serialize> Comparable<Option<T>> for T {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

impl<T: Serialize> Comparable<T> for &T {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

impl<T: Serialize> Comparable<Option<T>> for &T {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

impl Comparable<String> for &str {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

impl Comparable<Option<String>> for &str {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

impl<T> Comparable<T> for Column {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

impl<T> Comparable<T> for QueryBuilder {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

impl<T> Comparable<T> for RawExpr {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

impl<M: Model, T> Comparable<T> for ModelColumn<M, T> {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

// A column that may be `NULL` with one that may not, as `Post::user_id` with `User::id`.
impl<M: Model, T> Comparable<Option<T>> for ModelColumn<M, T> {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

impl<M: Model, T> Comparable<T> for ModelColumn<M, Option<T>> {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

/// A list that a column of `T` may be in: values that compare with `T`, as a `Vec`, an array
/// or a slice, or the rows of a subquery.
///
/// # Examples
///
/// ```
/// use athenna_database::prelude::*;
///
/// #[model]
/// pub struct User {
///     pub id: i64,
///     pub role: String,
/// }
///
/// let staff = User::role.is_in(["admin", "owner"]);
/// ```
#[diagnostic::on_unimplemented(
    message = "a column of `{T}` can't be in a `{Self}`",
    label = "expected a list of `{T}` or a subquery"
)]
pub trait ComparableList<T> {
    /// The list in the query.
    #[doc(hidden)]
    fn into_operand(self) -> Operand;
}

impl<T, I> ComparableList<T> for I
where
    I: IntoIterator,
    I::Item: Comparable<T> + Serialize,
{
    fn into_operand(self) -> Operand {
        self.into_iter().collect::<Vec<_>>().into()
    }
}

impl<T> ComparableList<T> for QueryBuilder {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

impl<T> ComparableList<T> for RawExpr {
    fn into_operand(self) -> Operand {
        self.into()
    }
}

/// A column of text, which has `like()`, `contains()` and the other patterns.
#[diagnostic::on_unimplemented(
    message = "a column of `{Self}` is not text",
    label = "`like()`, `contains()` and the other patterns are for columns of `String`"
)]
pub trait Text {}

impl Text for String {}

impl Text for Option<String> {}

/// A key of the model `M`: a value of the type of its key, or a text for a key of
/// `String`.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
///
/// #[model]
/// pub struct User {
///     pub id: i64,
/// }
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let users = User::find_many([3, 7]).await?;
/// # Ok(())
/// # }
/// ```
#[diagnostic::on_unimplemented(message = "a `{Self}` is not a key of `{M}`")]
pub trait KeyOf<M> {
    /// The key in the query.
    #[doc(hidden)]
    fn into_operand(self) -> Operand;
}

/// What `find()` and the other functions of a model take: a key, or a condition.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
///
/// #[model]
/// pub struct User {
///     pub id: i64,
///     pub email: String,
/// }
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let by_key = User::find(7).await?;
/// let by_email = User::find(User::email.eq("ana@example.com")).await?;
/// # Ok(())
/// # }
/// ```
///
/// A key of another type does not compile:
///
/// ```compile_fail
/// # use athenna_database::prelude::*;
/// # #[model] pub struct User { pub id: i64, pub email: String }
/// # async fn example() -> Result<(), DatabaseError> {
/// let user = User::find("7").await?; // `7`
/// # Ok(())
/// # }
/// ```
#[diagnostic::on_unimplemented(
    message = "a `{Self}` is not a key of `{M}` or a condition",
    label = "expected a key of `{M}`, as `7`, or a condition of its columns"
)]
pub trait Lookup<M> {
    /// The condition of the query.
    #[doc(hidden)]
    fn into_condition(self) -> Condition;
}

impl<M: Model> Lookup<M> for Condition {
    fn into_condition(self) -> Condition {
        self
    }
}

/// What `find_many()` of a model takes: a list of keys, or a condition.
///
/// # Examples
///
/// ```no_run
/// use athenna_database::prelude::*;
///
/// #[model]
/// pub struct User {
///     pub id: i64,
///     pub age: i32,
/// }
///
/// # async fn example() -> Result<(), DatabaseError> {
/// let some = User::find_many([3, 7]).await?;
/// let adults = User::find_many(User::age.ge(18)).await?;
/// # Ok(())
/// # }
/// ```
#[diagnostic::on_unimplemented(
    message = "a `{Self}` is not a list of keys of `{M}` or a condition",
    label = "expected keys of `{M}`, as `[3, 7]`, or a condition of its columns"
)]
pub trait LookupMany<M> {
    /// The condition of the query.
    #[doc(hidden)]
    fn into_condition(self) -> Condition;
}

impl<M: Model> LookupMany<M> for Condition {
    fn into_condition(self) -> Condition {
        self
    }
}

impl<M: Model, I> LookupMany<M> for I
where
    I: IntoIterator,
    I::Item: KeyOf<M> + Serialize,
{
    fn into_condition(self) -> Condition {
        crate::col(M::META.qualified_key()).is_in(self.into_iter().collect::<Vec<_>>())
    }
}

/// The impls of [`KeyOf`] and [`Lookup`] for the types of a key. One impl for each type,
/// bound to models of that key, so `User::find(7)` reads `7` as the type of `User::id`.
macro_rules! keys {
    ($($key:ty => $($value:ty),+;)*) => {$($(
        impl<M: Model<Key = $key>> KeyOf<M> for $value {
            fn into_operand(self) -> Operand {
                self.into()
            }
        }

        impl<M: Model<Key = $key>> Lookup<M> for $value {
            fn into_condition(self) -> Condition {
                crate::col(M::META.qualified_key()).eq(KeyOf::<M>::into_operand(self))
            }
        }
    )+)*};
}

keys! {
    i16 => i16, &i16;
    i32 => i32, &i32;
    i64 => i64, &i64;
    String => String, &str, &String;
    Uuid => Uuid, &Uuid;
}
