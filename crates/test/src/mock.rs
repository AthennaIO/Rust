//! `Mock`, which turns off every mock and fake of a test at once.

/// The mocks of a test.
///
/// The mocks themselves come from each package: `Users::mock().find()` from `athenna-ioc`,
/// `HttpClient::fake()` from `athenna-common`. `Mock` turns all of them off.
#[derive(Debug, Clone, Copy)]
pub struct Mock;

impl Mock {
    /// Turn off every mock of the services and the fake of the HTTP client. The services
    /// answer with their own code again.
    ///
    /// Each test of `cargo nextest run` has its own process, so a test only needs it to
    /// undo its mocks before it ends.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_ioc::prelude::*;
    /// use athenna_test::prelude::*;
    ///
    /// #[service]
    /// struct Clock;
    ///
    /// #[service]
    /// impl Clock {
    ///     fn hour(&self) -> u32 {
    ///         9
    ///     }
    /// }
    ///
    /// Clock::mock().hour().returns(12);
    /// Mock::restore_all();
    ///
    /// assert_eq!(Ioc::get::<Clock>().hour(), 9);
    /// ```
    pub fn restore_all() {
        athenna_ioc::mock::restore_all();
        athenna_common::__private::restore_fakes();
    }
}
