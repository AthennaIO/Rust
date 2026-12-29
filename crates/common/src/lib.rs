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
//! | [`Parser`] | Convert between formats: time, sizes, base64, forms, YAML, CSV, database URLs |
//! | [`Json`] | Read and change JSON values with paths such as `users[0].name` |
//! | [`ObjectBuilder`] | Build a JSON object key by key |
//! | [`Clean`] | Remove `null` and empty values from lists and objects |
//! | [`Filters`] | Check a value against the conditions of a request |
//! | [`PaginatedResponse`] | A page of a list, with its numbers and links |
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
mod color;
mod concurrently;
mod enums;
mod error;
mod exception;
mod exec;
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
mod sleep;
mod str;
mod time;
mod timeout;
mod url;
mod words;

#[doc(inline)]
pub use athenna_common_macros::{Enum, Exception};

pub use clean::Clean;
pub use color::{Color, Style};
pub use concurrently::Concurrently;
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
pub use json::{Json, ObjectBuilder};
pub use list::List;
pub use number::{Coordinate, Number};
pub use pagination::{PaginatedResponse, PaginationLinks, PaginationMeta, PaginationOptions};
pub use parser::{ConnectionObject, HtmlElement, Parser};
pub use path::{Path, PathDirs};
pub use retry::{Retrier, Retry, RetryBuilder};
pub use route::{Route, RouteMatcher};
pub use secret::Secret;
pub use sleep::{sleep, sleep_sync, sleep_while, sleep_while_sync};
pub use str::Str;
pub use time::Time;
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
        Clean, Color, CommandOutput, ConnectionObject, Coordinate, Direction, Enum, Error,
        Exception, Exec, File, FilterOptions, Filters, Folder, HtmlElement, Is, Json, Number,
        ObjectBuilder, OrderBy, PaginatedResponse, PaginationOptions, Parser, Path, PathDirs,
        Result, Retry, Secret, Str, Timeout, Ulid, Url, Uuid, Value, Where, WhereOperator, json,
    };
    // To read and write the streams of a file.
    pub use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    // Only their methods are needed, so their names stay free for the project.
    pub use crate::{Concurrently as _, List as _, Time as _, WithException as _};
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

    /// Turn off every fake of this crate. `Mock::restore_all()` of `athenna-test` calls it.
    #[cfg(feature = "testing")]
    #[doc(hidden)]
    pub fn restore_fakes() {
        #[cfg(feature = "http-client")]
        crate::http_client::restore_fake();
    }
}
