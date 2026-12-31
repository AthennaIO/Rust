//! Write tests for Athenna applications.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). Rust already has the
//! test runner and the asserts, so this crate brings what it lacks: `#[athenna::test]`,
//! a few asserts, and [`Mock`]. The mocks of the services come from `athenna-ioc`, and the
//! fake of the HTTP client from `athenna-common`, both turned on by this crate.
//!
//! Put it in `[dev-dependencies]`, so a normal build never has the mocks:
//!
//! ```toml
//! [dev-dependencies]
//! athenna = { version = "0.1", features = ["test"] }
//! ```
//!
//! Run the tests with `cargo nextest run`, which gives each test its own process, so a mock
//! never leaks from one test to another.
//!
//! # Examples
//!
//! ```
//! use athenna_test::prelude::*;
//!
//! #[athenna_test::test]
//! async fn a_subset_of_the_user() {
//!     let user = serde_json::json!({ "name": "Ana", "email": "ana@example.com" });
//!
//!     assert_subset!(user, serde_json::json!({ "name": "Ana" }));
//! }
//! ```
//!
//! | To | Use |
//! | --- | --- |
//! | Write a test | `#[athenna::test]` |
//! | Run a function before the test | `#[athenna::test(setup = function)]` |
//! | Fail a test that takes longer | `#[athenna::test(timeout = 30.seconds())]` |
//! | Give a test a database of its own, with real commits | `#[athenna::test(database = copy)]` |
//! | Run a test once for each case | `#[case(1)]` |
//! | Skip a test | `#[ignore]` |
//! | Expect a test to fail | `#[should_panic]` |
//! | Group tests | A module, and `cargo nextest run e2e::` |
//! | Compare two values | `assert_eq!()`, which shows a diff |
//! | Check a condition | `assert!()`, as `assert!(text.contains("Ana"))` |
//! | Check that there is no value | `assert!(value.is_none())` |
//! | Check the length of a list | `assert_eq!(list.len(), 2)` |
//! | Check an error | `assert!(matches!(result, Err(UserError::NotFound)))` |
//! | Check a part of a value | [`assert_subset!()`] |
//! | Match a text with a regular expression | [`assert_match!()`] |
//! | Compare two numbers with a margin | [`assert_close!()`] |
//! | Compare two lists in any order | [`assert_same_members!()`] |
//! | Check that a list has some items | [`assert_include_members!()`] |
//! | Check that a method was called once | `mock.assert_called_once()` |
//! | Replace a method of a service | `Service::mock().method()` |
//! | Answer the requests of the HTTP client | `HttpClient::fake().with(url, answer)` |
//! | Turn off every mock and fake | [`Mock::restore_all()`] |
//! | Match any argument | [`Match::any()`] |

// An assert fails the test the way `assert!` does: with a panic.
#![allow(clippy::panic)]

extern crate self as athenna_test;

mod assert;
mod mock;

pub use athenna_ioc::mock::Match;
pub use athenna_test_macros::test;
pub use mock::Mock;

/// Everything a test needs, in one import. `#[athenna::test]` is not here: written alone,
/// `#[test]` would be ambiguous with the one of Rust.
pub mod prelude {
    pub use crate::{
        Match, Mock, assert_close, assert_include_members, assert_match, assert_not_close,
        assert_not_include_members, assert_not_match, assert_not_same_members, assert_not_subset,
        assert_same_members, assert_subset,
    };
}

/// Used by the code that the macros write. Do not use it: it changes without notice.
#[doc(hidden)]
pub mod __private {
    pub use pretty_assertions::{assert_eq, assert_ne};

    pub use crate::assert::{
        close, include_members, matches, not_close, not_include_members, not_matches,
        not_same_members, not_subset, same_members, subset,
    };

    use std::cell::Cell;
    use std::fmt::Debug;
    use std::future::Future;
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::time::Duration;

    use athenna_config::Env;

    /// Run a test: `APP_ENV=test`, the `.env.test` file, the database of the test and the
    /// timeout.
    ///
    /// With a timeout, the test runs in a thread of its own, so even a test that blocks
    /// without `.await` fails when the time ends.
    ///
    /// # Panics
    ///
    /// When `.env.test` cannot be read, or the test takes longer than the timeout.
    #[doc(hidden)]
    pub fn run(timeout: Option<Duration>, test: impl FnOnce() + Send + 'static) {
        Env::set("APP_ENV", "test");

        if let Err(error) = Env::load() {
            panic!("the `.env.test` file cannot be read: {error}");
        }

        // The queries of the test run in a transaction of this process, which a command or
        // a server in another process cannot see: they refuse to query, unless the test
        // copies its database (`database = copy`), which sets it again.
        athenna_common::__private::harness::enter();
        Env::set("ATHENNA_TEST_DATABASE", "transaction");

        let Some(limit) = timeout else {
            return test();
        };
        let (done, finished) = mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            // Sent even when the test panics, so the wait ends at once.
            let _done = Done(done);

            test();
        });

        if let Err(RecvTimeoutError::Timeout) = finished.recv_timeout(limit) {
            panic!("the test took longer than {limit:?}");
        }

        if let Err(failure) = thread.join() {
            std::panic::resume_unwind(failure);
        }
    }

    /// Tells that the thread of the test ended, when it is dropped.
    struct Done(mpsc::Sender<()>);

    impl Drop for Done {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }

    /// Wait for an `async` test or setup, in a runtime of its own.
    ///
    /// # Panics
    ///
    /// When the runtime cannot start.
    #[doc(hidden)]
    pub fn block_on<F: Future>(future: F) -> F::Output {
        match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime.block_on(future),
            Err(error) => panic!("the runtime of the test cannot start: {error}"),
        }
    }

    /// What a test or a setup returned: a value, or a `Result` whose error fails the test.
    #[doc(hidden)]
    pub struct Outcome<V>(Cell<Option<V>>);

    impl<V> Outcome<V> {
        /// Keep the value.
        #[doc(hidden)]
        pub fn new(value: V) -> Self {
            Self(Cell::new(Some(value)))
        }

        fn take(&self) -> V {
            match self.0.take() {
                Some(value) => value,
                None => panic!("the value of the test was already taken"),
            }
        }
    }

    /// Chosen first, for a `Result` whose error has `Debug`.
    #[doc(hidden)]
    pub trait ViaDebugResult {
        /// What is inside the `Ok`.
        type Output;

        /// The value inside the `Ok`, or a failed test.
        fn value(&self, what: &str) -> Self::Output;
    }

    impl<T, E: Debug> ViaDebugResult for &&Outcome<Result<T, E>> {
        type Output = T;

        #[track_caller]
        fn value(&self, what: &str) -> T {
            match self.take() {
                Ok(value) => value,
                Err(error) => panic!("{what} returned an error: {error:?}"),
            }
        }
    }

    /// Chosen for a `Result` whose error has no `Debug`.
    #[doc(hidden)]
    pub trait ViaResult {
        /// What is inside the `Ok`.
        type Output;

        /// The value inside the `Ok`, or a failed test.
        fn value(&self, what: &str) -> Self::Output;
    }

    impl<T, E> ViaResult for &Outcome<Result<T, E>> {
        type Output = T;

        #[track_caller]
        fn value(&self, what: &str) -> T {
            match self.take() {
                Ok(value) => value,
                Err(_) => panic!("{what} returned an error, whose type has no `Debug`"),
            }
        }
    }

    /// Chosen for any other value.
    #[doc(hidden)]
    pub trait ViaValue {
        /// The value itself.
        type Output;

        /// The value itself.
        fn value(&self, what: &str) -> Self::Output;
    }

    impl<V> ViaValue for Outcome<V> {
        type Output = V;

        fn value(&self, _: &str) -> V {
            self.take()
        }
    }
}
