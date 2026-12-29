use std::fmt::Display;
use std::marker::PhantomData;
use std::pin::Pin;

use serde::de::DeserializeOwned;
use serde_json::Value as Json;

/// A function of Rust that every template may call, given to
/// [`View::add_function()`](crate::View::add_function): a closure with up to four
/// arguments, or an async closure.
///
/// Each argument is a type that `serde` reads, as `String`, `i64` or a struct. A missing
/// argument is `null`, so it fits an `Option`, and the extra ones are left out. The closure
/// returns a text, a number, a boolean, `()`, a `serde_json::Value`, an `Option` or a `Vec`
/// of these, or a `Result` of one of them, whose error stops the render with its text.
///
/// A template waits for an async closure with `await`, as `{{ await posts(user.id) }}`.
/// Only a render with `.await` calls it: it runs on a thread of its own and waits there,
/// while the other tasks go on. A render with `.sync()` that calls it fails.
///
/// A test with a paused clock of Tokio, as `#[tokio::test(start_paused = true)]`, waits
/// forever for an async function that sleeps: the clock does not move by itself while a
/// render waits on its thread. Leave the clock running in those tests.
///
/// # Examples
///
/// ```
/// use athenna_view::prelude::*;
///
/// View::add_function("cdn", |path: String| format!("/cdn/{path}"));
/// View::add_function("money", |cents: i64, currency: Option<String>| {
///     format!("{} {}.{:02}", currency.unwrap_or("USD".into()), cents / 100, cents % 100)
/// });
///
/// let html = View::render_raw("{{ cdn('app.css') }} {{ money(1990) }}", ()).sync()?;
///
/// assert_eq!(html, "/cdn/app.css USD 19.90");
/// # Ok::<(), athenna_view::ViewError>(())
/// ```
pub trait Function<Arguments>: Send + Sync + 'static {
    /// Whether the function is async.
    #[doc(hidden)]
    const WAITS: bool;

    /// Call the function with the arguments a template gives, as JSON.
    #[doc(hidden)]
    fn call(&self, name: &str, arguments: Vec<Json>) -> Called<'_>;
}

/// What a call of a [`Function`] gives: its result, or what an async one waits for.
#[doc(hidden)]
pub enum Called<'a> {
    /// The result.
    Done(Result<Returned, String>),
    /// What gives the result of an async function.
    Waiting(Pin<Box<dyn Future<Output = Result<Returned, String>> + 'a>>),
}

/// What a [`Function`] gives a template: a value, or HTML written as it is.
#[doc(hidden)]
pub enum Returned {
    /// A value as JSON.
    Json(Json),
    /// HTML from [`Html::safe()`].
    Html(String),
    /// A list with HTML among its items.
    List(Vec<Returned>),
}

/// HTML that a [`Function`] gives a template, written as it is by `{{ }}`, as `html.safe()`
/// of Edge. Escape what came from a user before putting it in.
///
/// # Examples
///
/// ```
/// use athenna_view::prelude::*;
///
/// View::add_function("icon", |name: String| {
///     Html::safe(format!(r#"<svg><use href="/icons.svg#{name}"/></svg>"#))
/// });
///
/// let html = View::render_raw("{{ icon('star') }}", ()).sync()?;
///
/// assert_eq!(html, r#"<svg><use href="/icons.svg#star"/></svg>"#);
/// # Ok::<(), athenna_view::ViewError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Html(String);

impl Html {
    /// Mark a text as HTML that `{{ }}` writes without escaping it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::add_function("docsBreak", || Html::safe("<br>"));
    ///
    /// assert_eq!(View::render_raw("a{{ docsBreak() }}b", ()).sync()?, "a<br>b");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn safe(html: impl Into<String>) -> Html {
        Html(html.into())
    }
}

/// Marks the closures that are [`Function`]s.
#[doc(hidden)]
pub struct Plain;

/// Marks the async closures that are [`Function`]s.
#[doc(hidden)]
pub struct Awaited;

/// A [`Function`] whatever its arguments, as the views keep it.
pub(crate) trait AnyFunction: Send + Sync {
    /// Whether the function is async.
    fn waits(&self) -> bool;

    /// Call the function with the arguments a template gives, as JSON.
    fn call(&self, name: &str, arguments: Vec<Json>) -> Called<'_>;
}

/// A [`Function`] with the type of its arguments left out.
pub(crate) struct Erased<F, Arguments>(F, PhantomData<fn() -> Arguments>);

impl<F, Arguments> Erased<F, Arguments> {
    pub(crate) fn new(function: F) -> Self {
        Erased(function, PhantomData)
    }
}

impl<F: Function<Arguments>, Arguments> AnyFunction for Erased<F, Arguments> {
    fn waits(&self) -> bool {
        F::WAITS
    }

    fn call(&self, name: &str, arguments: Vec<Json>) -> Called<'_> {
        self.0.call(name, arguments)
    }
}

/// What a [`Function`] may return to a template.
///
/// # Examples
///
/// ```
/// use athenna_view::prelude::*;
///
/// View::add_function("initials", |name: String| -> Result<String, String> {
///     match name.chars().next() {
///         Some(first) => Ok(first.to_string()),
///         None => Err("the name is empty".into()),
///     }
/// });
///
/// assert_eq!(View::render_raw("{{ initials('Ana') }}", ()).sync()?, "A");
/// assert!(View::render_raw("{{ initials('') }}", ()).sync().is_err());
/// # Ok::<(), athenna_view::ViewError>(())
/// ```
pub trait Output {
    /// The value, or the text of the error.
    #[doc(hidden)]
    fn into_output(self) -> Result<Returned, String>;
}

macro_rules! output {
    ($($kind:ty),*) => {
        $(
            impl Output for $kind {
                fn into_output(self) -> Result<Returned, String> {
                    Ok(Returned::Json(Json::from(self)))
                }
            }
        )*
    };
}

output!(
    String, &str, bool, i8, i16, i32, i64, isize, u8, u16, u32, u64, usize, f32, f64, Json
);

impl Output for () {
    fn into_output(self) -> Result<Returned, String> {
        Ok(Returned::Json(Json::Null))
    }
}

impl Output for Html {
    fn into_output(self) -> Result<Returned, String> {
        Ok(Returned::Html(self.0))
    }
}

impl<T: Output> Output for Option<T> {
    fn into_output(self) -> Result<Returned, String> {
        match self {
            Some(value) => value.into_output(),
            None => Ok(Returned::Json(Json::Null)),
        }
    }
}

impl<T: Output> Output for Vec<T> {
    fn into_output(self) -> Result<Returned, String> {
        let items = self
            .into_iter()
            .map(Output::into_output)
            .collect::<Result<Vec<_>, _>>()?;

        if !items.iter().all(|item| matches!(item, Returned::Json(_))) {
            return Ok(Returned::List(items));
        }

        Ok(Returned::Json(Json::Array(
            items
                .into_iter()
                .filter_map(|item| match item {
                    Returned::Json(json) => Some(json),
                    Returned::Html(_) | Returned::List(_) => None,
                })
                .collect(),
        )))
    }
}

impl<T: Output, E: Display> Output for Result<T, E> {
    fn into_output(self) -> Result<Returned, String> {
        match self {
            Ok(value) => value.into_output(),
            Err(error) => Err(error.to_string()),
        }
    }
}

/// Read the argument at `position`, from 1, as the type the closure asks.
fn argument<T: DeserializeOwned>(
    name: &str,
    position: usize,
    value: Option<Json>,
) -> Result<T, String> {
    // The message has the function and the position, never the value of the data.
    serde_json::from_value(value.unwrap_or(Json::Null))
        .map_err(|_| format!("The argument {position} of {name}() is not valid"))
}

macro_rules! function {
    ($(($kind:ident, $value:ident, $position:literal)),*) => {
        impl<F, R, $($kind),*> Function<(Plain, $($kind,)*)> for F
        where
            F: Fn($($kind),*) -> R + Send + Sync + 'static,
            R: Output,
            $($kind: DeserializeOwned,)*
        {
            const WAITS: bool = false;

            #[allow(unused_variables, unused_mut)]
            fn call(&self, name: &str, arguments: Vec<Json>) -> Called<'_> {
                let mut arguments = arguments.into_iter();
                $(
                    let $value = match argument::<$kind>(name, $position, arguments.next()) {
                        Ok(value) => value,
                        Err(error) => return Called::Done(Err(error)),
                    };
                )*

                Called::Done((self)($($value),*).into_output())
            }
        }

        impl<F, R, $($kind),*> Function<(Awaited, $($kind,)*)> for F
        where
            F: AsyncFn($($kind),*) -> R + Send + Sync + 'static,
            R: Output,
            $($kind: DeserializeOwned + 'static,)*
        {
            const WAITS: bool = true;

            #[allow(unused_variables, unused_mut)]
            fn call(&self, name: &str, arguments: Vec<Json>) -> Called<'_> {
                let mut arguments = arguments.into_iter();
                $(
                    let $value = match argument::<$kind>(name, $position, arguments.next()) {
                        Ok(value) => value,
                        Err(error) => return Called::Done(Err(error)),
                    };
                )*

                Called::Waiting(Box::pin(async move { (self)($($value),*).await.into_output() }))
            }
        }
    };
}

function!();
function!((A, a, 1));
function!((A, a, 1), (B, b, 2));
function!((A, a, 1), (B, b, 2), (C, c, 3));
function!((A, a, 1), (B, b, 2), (C, c, 3), (D, d, 4));
