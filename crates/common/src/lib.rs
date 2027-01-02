//! Helpers shared by every Athenna crate, and useful in any project.
//!
//! | Helper | Use it to |
//! | --- | --- |
//! | [`Str`] | Create random texts, identifiers and codes, and change texts |
//! | [`Is`] | Check a value: a UUID, a CPF, an empty list, the type of a JSON value |
//! | [`Number`] | Work with numbers: averages, distances, random integers |
//! | [`Exception`](struct@Exception) | Add a status, a code and a help text to any error |
//! | [`Enum`](trait@Enum) | List the values of an enum, and convert them from and to text |
//! | [`Secret`] | Keep a password or key that never appears in a log |
//! | [`Time`] | Write an amount of time: `15.minutes()` |
//! | [`Clock`] | Read the time of now, which a test may move: `Clock::now()` |
//! | [`Size`] | Write a size in bytes: `16.megabytes()` |
//! | [`Parser`] | Convert between formats: time, sizes, base64, forms, YAML, CSV, database URLs |
//! | [`Json`] | Read and change JSON values with paths such as `users[0].name` |
//! | [`ObjectBuilder`] | Build a JSON object key by key |
//! | [`Clean`] | Remove `null` and empty values from lists and objects |
//! | [`Filters`] | Check a value against the conditions of a request |
//! | [`PaginatedResponse`] | A page of a list, with its numbers and links |
//! | [`CursorPaginatedResponse`] | A page of a list that starts after a cursor |
//! | [`List`] | `unique`, `random`, `group_by` and other methods for any list |
//! | [`sleep()`] | Wait for some time: `sleep(5.seconds()).await` |
//! | [`Timeout`] | Stop waiting for something that takes too long |
//! | [`Retry`] | Try again when something fails |
//! | [`Concurrently`] | Run an `async` function for many items at the same time |
//! | [`Path`] | Find the folders of the project: `Path::views("users/index.html")` |
//! | [`File`] | Read, write, copy and move a file |
//! | [`Folder`] | Read a folder and find its files by a pattern |
//! | [`Exec`] | Run programs of the computer, such as `git` |
//! | [`Color`] | Paint texts in the terminal: `Color::yellow().bold().paint("Done")` |
//! | `HttpClient` | Send HTTP requests, with the `http-client` feature |
//! | [`Url`] | Join a base URL with a path, and find the path of a URL inside a base |
//! | [`Route`] | Read the params and the query of a route such as `/users/:id` |
//!
//! One import brings all of them:
//!
//! ```
//! use athenna_common::prelude::*;
//!
//! let token = Str::random(40);
//!
//! assert!(!Is::empty(&token));
//! ```
//!
//! # Errors
//!
//! Errors are normal Rust enums, and `Exception` adds what an API needs to answer.
//! `#[derive(Error)]` comes from [`thiserror`](https://docs.rs/thiserror), which has
//! to be in the `Cargo.toml` of the project too.
//!
//! ```
//! use athenna_common::prelude::*;
//!
//! #[derive(Debug, Error, Exception)]
//! pub enum BookingError {
//!     #[error("this time is already taken")]
//!     #[exception(status = 409, help = "Choose another time.")]
//!     TimeTaken,
//! }
//!
//! fn book() -> Result<()> {
//!     Err(BookingError::TimeTaken)?
//! }
//!
//! assert_eq!(book().unwrap_err().status, 409);
//! ```

// The macros write `::athenna_common`, which this crate only has with this line.
extern crate self as athenna_common;

mod clean;
mod clock;
mod color;
mod concurrently;
mod duration;
mod enums;
mod error;
mod exception;
mod exec;
#[cfg(feature = "testing")]
#[doc(hidden)]
pub mod fakes;
mod file;
mod filters;
mod folder;
#[cfg(feature = "http-client")]
mod http_client;
mod is;
mod json;
mod list;
mod number;
mod pagination;
mod parser;
mod path;
mod random;
mod retry;
mod route;
mod secret;
mod size;
mod sleep;
mod str;

/// Streams: values that arrive one by one, as the rows of a database or the pieces of a
/// file, without a whole list in memory. [`iter()`](stream::iter) makes one of a list,
/// [`StreamExt`](stream::StreamExt) changes one as an iterator, and
/// [`stream!`](stream::stream) and [`try_stream!`](stream::try_stream) write one with
/// `yield`.
///
/// # Examples
///
/// ```
/// use athenna_common::stream::{self, StreamExt};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// let pages = stream::stream! {
///     for page in 1..=3 {
///         yield format!("page {page}");
///     }
/// };
/// let names: Vec<String> = pages.map(|page| page.to_uppercase()).collect().await;
///
/// assert_eq!(names, ["PAGE 1", "PAGE 2", "PAGE 3"]);
/// assert_eq!(stream::iter([1, 2]).map(|number| number * 2).collect::<Vec<_>>().await, [2, 4]);
/// # }
/// ```
pub mod stream {
    pub use async_stream::{stream, try_stream};
    pub use futures_util::stream::*;
}
/// Dates and times, from [jiff](https://docs.rs/jiff): a [`Timestamp`] is a moment, the type
/// of a column such as `created_at`, and a [`ZonedDateTime`](time::ZonedDateTime) is a moment
/// in a time zone, to show it to a person. Read the time of now with [`Clock::now()`].
///
/// # Examples
///
/// ```
/// use athenna_common::time::{Timestamp, civil::date};
///
/// let launch: Timestamp = "2026-10-05T19:30:00Z".parse()?;
/// let day = launch.in_tz("America/Sao_Paulo")?.date();
///
/// assert_eq!(day, date(2026, 10, 5));
/// # Ok::<(), athenna_common::time::Error>(())
/// ```
pub mod time {
    pub use jiff::{
        Error, RoundMode, SignedDuration, Span, SpanRound, Timestamp, TimestampRound, Unit,
        ZonedDateTime, ZonedDateTimeRound, civil, fmt, tz,
    };
}
mod timeout;
mod url;
mod words;

#[doc(inline)]
pub use athenna_common_macros::{Enum, Exception};

pub use clean::Clean;
pub use clock::Clock;
pub use color::{Color, Style};
pub use concurrently::Concurrently;
pub use duration::Time;
pub use enums::Enum;
pub use error::CommonError;
pub use exception::{Exception, ExceptionData, Result, WithException};
pub use exec::{Command, CommandOutput, Exec};
pub use file::{File, FileLoad};
pub use filters::{Direction, FilterOptions, Filters, OrderBy, Where, WhereOperator};
pub use folder::{Folder, FolderLoad};
#[cfg(feature = "http-client")]
pub use http::Method;
#[cfg(feature = "http-client")]
pub use http_client::{
    Body, ClientRequest, ClientResponse, ClientStream, CookieJar, FormData, HttpClient,
    HttpClientBuilder, RetryObject, Timings,
};
#[cfg(all(feature = "http-client", feature = "testing"))]
pub use http_client::{FakeAnswer, FakeResponse, FakeSequence, HttpFake, IntoFakeAnswer};
pub use indexmap::IndexMap;
pub use is::{Is, MaybeEmpty, MaybeNull};
pub use jiff::Timestamp;
pub use json::{Json, ObjectBuilder};
pub use list::List;
pub use number::{Coordinate, Number};
pub use pagination::{
    CursorPaginatedResponse, CursorPaginationLinks, CursorPaginationMeta, PaginatedResponse,
    PaginationLinks, PaginationMeta, PaginationOptions,
};
pub use parser::{ConnectionObject, HtmlElement, Parser};
pub use path::{Path, PathDirs};
pub use retry::{Retrier, Retry, RetryBuilder};
pub use route::{Route, RouteMatcher};
pub use secret::Secret;
pub use size::Size;
pub use sleep::{sleep, sleep_sync, sleep_while, sleep_while_sync};
pub use str::Str;
pub use timeout::{Timeout, TimeoutBuilder, TimeoutWork};
pub use url::Url;

pub use serde_json::{Value, json};
pub use thiserror::Error;
pub use ulid::Ulid;
pub use uuid::Uuid;

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use std::time::Duration;

    pub use crate::{
        Clean, Clock, Color, CommandOutput, ConnectionObject, Coordinate, CursorPaginatedResponse,
        Direction, Enum, Error, Exception, Exec, File, FilterOptions, Filters, Folder, HtmlElement,
        Is, Json, Number, ObjectBuilder, OrderBy, PaginatedResponse, PaginationOptions, Parser,
        Path, PathDirs, Result, Retry, Secret, Str, Timeout, Timestamp, Ulid, Url, Uuid, Value,
        Where, WhereOperator, json,
    };
    // To read and write the streams of a file.
    pub use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    // Only their methods are needed, so their names stay free for the project.
    pub use crate::{Concurrently as _, List as _, Size as _, Time as _, WithException as _};
    #[cfg(feature = "http-client")]
    pub use crate::{FormData, HttpClient, HttpClientBuilder};
    pub use crate::{sleep, sleep_sync, sleep_while, sleep_while_sync};
}

/// Used by the code that the macros write. Do not use it: it changes without notice.
#[doc(hidden)]
pub mod __private {
    pub use crate::describe_error;
    pub use crate::enums::{deserialize_enum, parse_enum};
    pub use crate::exception::{Describer, Description, to_value};
    pub use crate::file::iso_text;
    pub use crate::secret::with_exposed_secrets;
    pub use inventory;
    pub use serde;

    /// Whether `#[athenna::test]` runs in this process. Only the harness sets it, never a
    /// variable of the environment, so a build for production never sees it.
    #[cfg(feature = "testing")]
    #[doc(hidden)]
    pub mod harness {
        use std::sync::atomic::{AtomicBool, Ordering};

        static RUNNING: AtomicBool = AtomicBool::new(false);

        /// `#[athenna::test]` starts a test in this process.
        #[doc(hidden)]
        pub fn enter() {
            RUNNING.store(true, Ordering::Release);
        }

        /// Whether a test of `#[athenna::test]` runs in this process.
        #[doc(hidden)]
        pub fn running() -> bool {
            RUNNING.load(Ordering::Acquire)
        }
    }

    #[cfg(feature = "testing")]
    pub use crate::fakes;

    /// Turn off every fake, also the ones of the other packages. `Mock::restore_all()` of `athenna-test` calls it.
    #[cfg(feature = "testing")]
    #[doc(hidden)]
    pub fn restore_fakes() {
        #[cfg(feature = "http-client")]
        crate::http_client::restore_fake();
        crate::fakes::restore();
    }
}
