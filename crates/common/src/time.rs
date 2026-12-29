use std::time::Duration;

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;

/// Write an amount of time as a person says it: `15.minutes()`.
///
/// It works with any number and returns the `Duration` of Rust, so two of them can be
/// added: `1.minutes() + 30.seconds()`. A negative number is no time at all.
///
/// To read the time from a text, such as `"15m"` in a configuration, use
/// [`Parser::time_to_duration`](crate::Parser::time_to_duration).
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// assert_eq!(2.hours(), Duration::from_secs(7200));
/// assert_eq!(1.5.hours(), 90.minutes());
/// ```
pub trait Time: private::Amount {
    /// Read the number as milliseconds. There are 1000 in a second.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(500.milliseconds(), Duration::from_millis(500));
    /// ```
    fn milliseconds(self) -> Duration {
        // `times` only knows units of a second or more, so it is divided after.
        self.times(1) / 1000
    }

    /// Read the number as seconds.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(30.seconds(), Duration::from_secs(30));
    /// ```
    fn seconds(self) -> Duration {
        self.times(1)
    }

    /// Read the number as minutes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(2.minutes(), 120.seconds());
    /// ```
    fn minutes(self) -> Duration {
        self.times(MINUTE)
    }

    /// Read the number as hours.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(2.hours(), 120.minutes());
    /// ```
    fn hours(self) -> Duration {
        self.times(HOUR)
    }

    /// Read the number as days of 24 hours.
    ///
    /// Do not use it to find the same time of another day: where the clock changes in
    /// summer, a day may have 23 or 25 hours.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(1.days(), 24.hours());
    /// ```
    fn days(self) -> Duration {
        self.times(DAY)
    }

    /// Read the number as weeks of 7 days.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(1.weeks(), 7.days());
    /// ```
    fn weeks(self) -> Duration {
        self.times(WEEK)
    }
}

/// Outside of the crate, only the units appear in the list of methods of a number.
mod private {
    use std::time::Duration;

    pub trait Amount: Sized {
        /// Convert to a time, in a unit that has this many seconds.
        #[doc(hidden)]
        fn times(self, seconds: u64) -> Duration;
    }
}

macro_rules! integers {
    ($($integer:ty),*) => {
        $(
            impl Time for $integer {}

            impl private::Amount for $integer {
                fn times(self, seconds: u64) -> Duration {
                    // The only conversion that fails is the one of a negative number, and
                    // the longest time is better than an overflow.
                    let number = u64::try_from(self).unwrap_or(0);

                    Duration::from_secs(number.saturating_mul(seconds))
                }
            }
        )*
    };
}

integers!(u8, u16, u32, u64, usize, i32, i64);

impl Time for f64 {}

impl private::Amount for f64 {
    fn times(self, seconds: u64) -> Duration {
        let seconds = self * seconds as f64;

        match Duration::try_from_secs_f64(seconds) {
            Ok(duration) => duration,
            Err(_) if seconds > 0.0 => Duration::MAX,
            Err(_) => Duration::ZERO,
        }
    }
}
