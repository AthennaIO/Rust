//! The clock of the application, which a test may move.

use jiff::Timestamp;

/// The clock of the application. Read the time of now with [`Clock::now()`], never with
/// `Timestamp::now()` or `SystemTime::now()`, so a test may move it with `Clock::travel()`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let trial_ends_at = Clock::now() + 30.days();
///
/// assert!(trial_ends_at > Clock::now());
/// ```
pub struct Clock;

impl Clock {
    /// The time of now, to the microsecond: the precision of a `timestamptz` of PostgreSQL,
    /// so a time that the database kept compares equal to the one that was written.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    ///
    /// let now = Clock::now();
    ///
    /// assert_eq!(now.subsec_nanosecond() % 1000, 0);
    /// ```
    #[must_use]
    pub fn now() -> Timestamp {
        #[cfg(feature = "testing")]
        if let Some(pinned) = fake::pinned() {
            return pinned;
        }

        microseconds(Timestamp::now())
    }
}

/// The time without its nanoseconds, as PostgreSQL keeps it.
fn microseconds(time: Timestamp) -> Timestamp {
    Timestamp::from_microsecond(time.as_microsecond()).unwrap_or(time)
}

#[cfg(feature = "testing")]
mod fake {
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::time::Duration;

    use jiff::Timestamp;

    use super::{Clock, microseconds};

    /// The microseconds of the time that the test chose, or `REAL` for the clock of the
    /// computer. A number, so that reading the clock never waits for a lock.
    static PINNED: AtomicI64 = AtomicI64::new(REAL);

    const REAL: i64 = i64::MIN;

    pub(super) fn pinned() -> Option<Timestamp> {
        match PINNED.load(Ordering::SeqCst) {
            REAL => None,
            pinned => Timestamp::from_microsecond(pinned).ok(),
        }
    }

    fn pin(time: Timestamp) {
        crate::fakes::on_restore(Clock::travel_back);
        PINNED.store(microseconds(time).as_microsecond(), Ordering::SeqCst);
    }

    impl Clock {
        /// Move the clock forward, and stop it there until [`Clock::travel_back()`], as the
        /// `travel` of Laravel. Two travels add up. Only with the feature `testing`.
        ///
        /// # Examples
        ///
        /// ```rust standalone_crate
        /// use athenna_common::prelude::*;
        ///
        /// let invitation_expires_at = Clock::now() + 1.days();
        ///
        /// Clock::travel(25.hours());
        ///
        /// assert!(Clock::now() > invitation_expires_at);
        /// ```
        pub fn travel(duration: Duration) {
            let now = Self::now();

            pin(now.saturating_add(duration).unwrap_or(now));
        }

        /// Move the clock to a time, and stop it there until [`Clock::travel_back()`]. A time
        /// in the past works too. Only with the feature `testing`.
        ///
        /// # Examples
        ///
        /// ```rust standalone_crate
        /// use athenna_common::prelude::*;
        ///
        /// let new_year: Timestamp = "2027-01-01T00:00:00Z".parse()?;
        ///
        /// Clock::travel_to(new_year);
        ///
        /// assert_eq!(Clock::now(), new_year);
        /// # Ok::<(), athenna_common::time::Error>(())
        /// ```
        pub fn travel_to(time: Timestamp) {
            pin(time);
        }

        /// Stop the clock where it is, so each `Clock::now()` returns the same time until
        /// [`Clock::travel_back()`]. Only with the feature `testing`.
        ///
        /// # Examples
        ///
        /// ```rust standalone_crate
        /// use athenna_common::prelude::*;
        ///
        /// Clock::freeze();
        ///
        /// let created_at = Clock::now();
        ///
        /// assert_eq!(Clock::now(), created_at);
        /// ```
        pub fn freeze() {
            pin(Self::now());
        }

        /// Give the clock back the time of the computer. `Mock::restore_all()` calls it
        /// too. Only with the feature `testing`.
        ///
        /// # Examples
        ///
        /// ```rust standalone_crate
        /// use athenna_common::prelude::*;
        ///
        /// let today = Clock::now();
        ///
        /// Clock::travel(1.weeks());
        /// Clock::travel_back();
        ///
        /// assert!(Clock::now() < today + 1.days());
        /// ```
        pub fn travel_back() {
            PINNED.store(REAL, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::microseconds;

    // The clock of macOS is already in microseconds, so only Linux would show this in a test
    // of `Clock::now()`.
    #[test]
    fn the_time_keeps_no_nanoseconds() -> Result<(), jiff::Error> {
        let time = Timestamp::new(1_800_000_000, 123_456_789)?;

        assert_eq!(
            microseconds(time),
            Timestamp::new(1_800_000_000, 123_456_000)?
        );

        Ok(())
    }
}
