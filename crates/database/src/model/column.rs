//! The typed columns of a model, as `User::age`: the conditions of 1b, checked by type.

use std::fmt;
use std::marker::PhantomData;

use super::{Comparable, ComparableList, Model, Text};
use crate::{Column, Condition, Operand, Ordered, col};

/// A column of the model `M` whose values are `T`, as `User::age`: `#[model]` writes one
/// for each field. A condition compares it only with what fits `T`, so `User::age.ge("18")`
/// does not compile; `is_null()` is only for columns of `Option`, `like()` only for text.
/// It goes with its table, as `users.age`, so a join never makes it ambiguous.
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
///     pub age: i32,
///     pub bio: Option<String>,
/// }
///
/// let adults = User::age.ge(18) & User::bio.is_not_null();
/// let query = User::query().filter(adults).order_by(User::name);
/// ```
///
/// A value of another type, `is_null()` on a column that is never `NULL` and `like()` on a
/// column that is not text do not compile:
///
/// ```compile_fail
/// # use athenna_database::prelude::*;
/// # #[model] pub struct User { pub id: i64, pub name: String, pub age: i32 }
/// let adults = User::age.ge("18"); // `18`
/// ```
///
/// ```compile_fail
/// # use athenna_database::prelude::*;
/// # #[model] pub struct User { pub id: i64, pub name: String, pub age: i32 }
/// let unnamed = User::name.is_null(); // only for a column of `Option`
/// ```
///
/// ```compile_fail
/// # use athenna_database::prelude::*;
/// # #[model] pub struct User { pub id: i64, pub name: String, pub age: i32 }
/// let some = User::age.like("1%"); // only for a column of `String`
/// ```
pub struct ModelColumn<M, T> {
    name: &'static str,
    model: PhantomData<fn() -> (M, T)>,
}

impl<M, T> Clone for ModelColumn<M, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<M, T> Copy for ModelColumn<M, T> {}

impl<M, T> fmt::Debug for ModelColumn<M, T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("ModelColumn")
            .field(&self.name)
            .finish()
    }
}

impl<M, T> ModelColumn<M, T> {
    /// The column of this name. Written by `#[model]`.
    #[doc(hidden)]
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            model: PhantomData,
        }
    }

    /// The name of the column, without its table.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_database::prelude::*;
    ///
    /// #[model]
    /// pub struct User {
    ///     pub id: i64,
    ///     #[column("full_name")]
    ///     pub name: String,
    /// }
    ///
    /// assert_eq!(User::name.name(), "full_name");
    /// ```
    pub const fn name(&self) -> &'static str {
        self.name
    }
}

impl<M: Model, T> ModelColumn<M, T> {
    /// The column with its table, as `users.age`.
    fn column(self) -> Column {
        col(format!("{}.{}", M::META.table, self.name))
    }

    /// Equal to. On a column of `Option`, `eq(None)` is `IS NULL`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub name: String }
    /// let ana = User::name.eq("Ana");
    /// ```
    pub fn eq(self, value: impl Comparable<T>) -> Condition {
        self.column().eq(value.into_operand())
    }

    /// Not equal to. On a column of `Option`, `ne(None)` is `IS NOT NULL`; a row whose column
    /// is `NULL` is not different from a value in SQL, so `ne` leaves it out.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub role: String }
    /// let others = User::role.ne("admin");
    /// ```
    pub fn ne(self, value: impl Comparable<T>) -> Condition {
        self.column().ne(value.into_operand())
    }

    /// Greater than.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Order { pub id: i64, pub total: i64 }
    /// let big = Order::total.gt(100);
    /// ```
    pub fn gt(self, value: impl Comparable<T>) -> Condition {
        self.column().gt(value.into_operand())
    }

    /// Greater than or equal to.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub age: i32 }
    /// let adults = User::age.ge(18);
    /// ```
    pub fn ge(self, value: impl Comparable<T>) -> Condition {
        self.column().ge(value.into_operand())
    }

    /// Less than.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub age: i32 }
    /// let minors = User::age.lt(18);
    /// ```
    pub fn lt(self, value: impl Comparable<T>) -> Condition {
        self.column().lt(value.into_operand())
    }

    /// Less than or equal to.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Product { pub id: i64, pub stock: i32 }
    /// let low = Product::stock.le(5);
    /// ```
    pub fn le(self, value: impl Comparable<T>) -> Condition {
        self.column().le(value.into_operand())
    }

    /// Between two values, or columns, both included.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Post { pub id: i64, pub votes: i64 }
    /// let some = Post::votes.between(1, 100);
    /// ```
    pub fn between(self, low: impl Comparable<T>, high: impl Comparable<T>) -> Condition {
        self.column()
            .between(low.into_operand(), high.into_operand())
    }

    /// Below the first value or above the second.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Parcel { pub id: i64, pub weight: i32 }
    /// let outliers = Parcel::weight.not_between(40, 150);
    /// ```
    pub fn not_between(self, low: impl Comparable<T>, high: impl Comparable<T>) -> Condition {
        self.column()
            .not_between(low.into_operand(), high.into_operand())
    }

    /// In a list, as a `Vec`, an array or a slice, or in the rows of a subquery. An empty
    /// list matches no row.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub role: String }
    /// let staff = User::role.is_in(["admin", "owner"]);
    /// let followed = User::id.is_in(Database::table("follows").select(["followed_id"]));
    /// ```
    pub fn is_in(self, list: impl ComparableList<T>) -> Condition {
        self.column().is_in(list.into_operand())
    }

    /// Not in a list, or in the rows of a subquery. A row whose column is `NULL` is left out,
    /// as in SQL, and an empty list matches every row.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Post { pub id: i64, pub status: String }
    /// let open = Post::status.is_not_in(["draft", "archived"]);
    /// ```
    pub fn is_not_in(self, list: impl ComparableList<T>) -> Condition {
        self.column().is_not_in(list.into_operand())
    }

    /// [`ModelColumn::eq()`] when there is a value, and no condition with `None`:
    /// `filter()` skips it, for the fields of a search that came empty.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub role: String }
    /// let role: Option<String> = None;
    /// let query = User::query().filter(User::role.eq_if_some(role)); // every role
    /// ```
    pub fn eq_if_some(self, value: Option<impl Comparable<T>>) -> Option<Condition> {
        value.map(|value| self.eq(value))
    }
}

impl<M: Model, T: Text> ModelColumn<M, T> {
    /// Matches a pattern of `LIKE`, where `%` is any text and `_` one character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub email: String }
    /// let company = User::email.like("%@example.com");
    /// ```
    pub fn like(self, pattern: impl AsRef<str>) -> Condition {
        self.column().like(pattern.as_ref())
    }

    /// [`ModelColumn::like()`] without telling capitals apart.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub name: String }
    /// let anas = User::name.ilike("ana%");
    /// ```
    pub fn ilike(self, pattern: impl AsRef<str>) -> Condition {
        self.column().ilike(pattern.as_ref())
    }

    /// Starts with the text, where `%` and `_` are plain characters.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct Product { pub id: i64, pub sku: String }
    /// let shoes = Product::sku.starts_with("SHOE-");
    /// ```
    pub fn starts_with(self, text: impl AsRef<str>) -> Condition {
        self.column().starts_with(text)
    }

    /// Ends with the text, where `%` and `_` are plain characters.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub email: String }
    /// let company = User::email.ends_with("@example.com");
    /// ```
    pub fn ends_with(self, text: impl AsRef<str>) -> Condition {
        self.column().ends_with(text)
    }

    /// Has the text anywhere, where `%` and `_` are plain characters.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub name: String }
    /// let limas = User::name.contains("Lima");
    /// ```
    pub fn contains(self, text: impl AsRef<str>) -> Condition {
        self.column().contains(text)
    }

    /// [`ModelColumn::contains()`] when there is a text, and no condition with `None` or an
    /// empty text, as an empty field of a search form.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub name: String }
    /// let name = Some("lima");
    /// let query = User::query().filter(User::name.contains_if_some(name));
    /// ```
    pub fn contains_if_some(self, text: Option<impl AsRef<str>>) -> Option<Condition> {
        self.column().contains_if_some(text)
    }
}

impl<M: Model, T> ModelColumn<M, Option<T>> {
    /// `IS NULL`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub bio: Option<String> }
    /// let without_bio = User::bio.is_null();
    /// ```
    pub fn is_null(self) -> Condition {
        self.column().is_null()
    }

    /// `IS NOT NULL`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_database::prelude::*;
    /// # #[model] pub struct User { pub id: i64, pub bio: Option<String> }
    /// let with_bio = User::bio.is_not_null();
    /// ```
    pub fn is_not_null(self) -> Condition {
        self.column().is_not_null()
    }
}

impl<M: Model, T> From<ModelColumn<M, T>> for Column {
    fn from(column: ModelColumn<M, T>) -> Self {
        column.column()
    }
}

impl<M: Model, T> From<ModelColumn<M, T>> for Operand {
    fn from(column: ModelColumn<M, T>) -> Self {
        column.column().into()
    }
}

impl<M: Model, T> From<ModelColumn<M, T>> for Ordered {
    fn from(column: ModelColumn<M, T>) -> Self {
        String::from(column).into()
    }
}

impl<M: Model, T> From<ModelColumn<M, T>> for String {
    fn from(column: ModelColumn<M, T>) -> Self {
        format!("{}.{}", M::META.table, column.name)
    }
}
