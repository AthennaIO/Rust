use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The time that a [`Rule`] counts: the calls of the last second, minute, hour, day or
/// month.
///
/// The windows slide: `Window::Month` is the last 30 days, not the month of the calendar.
///
/// # Examples
///
/// ```
/// use athenna_throttle::Window;
///
/// assert_eq!(Window::Month.to_string(), "month");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Window {
    /// The last second.
    Second,
    /// The last minute.
    Minute,
    /// The last hour.
    Hour,
    /// The last day.
    Day,
    /// The last 30 days.
    Month,
}

impl Window {
    /// The size of the window. A month is 30 days.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// use athenna_throttle::Window;
    ///
    /// assert_eq!(Window::Minute.duration(), Duration::from_secs(60));
    /// assert_eq!(Window::Month.duration(), Duration::from_secs(30 * 86_400));
    /// ```
    pub const fn duration(self) -> Duration {
        Duration::from_secs(match self {
            Self::Second => 1,
            Self::Minute => 60,
            Self::Hour => 3_600,
            Self::Day => 86_400,
            Self::Month => 30 * 86_400,
        })
    }

    const ALL: [Self; 5] = [
        Self::Second,
        Self::Minute,
        Self::Hour,
        Self::Day,
        Self::Month,
    ];

    const fn index(self) -> usize {
        match self {
            Self::Second => 0,
            Self::Minute => 1,
            Self::Hour => 2,
            Self::Day => 3,
            Self::Month => 4,
        }
    }
}

impl fmt::Display for Window {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Second => "second",
            Self::Minute => "minute",
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Month => "month",
        })
    }
}

/// How many calls a [`Window`] allows, as "600 per minute".
///
/// # Examples
///
/// ```
/// use athenna_throttle::{Rule, Window};
///
/// let rule = Rule::per_minute(600);
///
/// assert_eq!(rule.window, Window::Minute);
/// assert_eq!(rule.limit, 600);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rule {
    /// The time that the rule counts.
    pub window: Window,
    /// How many calls fit in the window.
    pub limit: u64,
}

impl Rule {
    /// Allow `limit` calls in any second.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Rule;
    ///
    /// let rule = Rule::per_second(10);
    /// ```
    pub const fn per_second(limit: u64) -> Self {
        Self {
            window: Window::Second,
            limit,
        }
    }

    /// Allow `limit` calls in any minute.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Rule;
    ///
    /// let rule = Rule::per_minute(600);
    /// ```
    pub const fn per_minute(limit: u64) -> Self {
        Self {
            window: Window::Minute,
            limit,
        }
    }

    /// Allow `limit` calls in any hour.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Rule;
    ///
    /// let rule = Rule::per_hour(1_000);
    /// ```
    pub const fn per_hour(limit: u64) -> Self {
        Self {
            window: Window::Hour,
            limit,
        }
    }

    /// Allow `limit` calls in any day.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Rule;
    ///
    /// let rule = Rule::per_day(10_000);
    /// ```
    pub const fn per_day(limit: u64) -> Self {
        Self {
            window: Window::Day,
            limit,
        }
    }

    /// Allow `limit` calls in any 30 days.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Rule;
    ///
    /// let rule = Rule::per_month(200_000);
    /// ```
    pub const fn per_month(limit: u64) -> Self {
        Self {
            window: Window::Month,
            limit,
        }
    }
}

/// The size of each window in milliseconds. `Throttle::window()` changes one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Windows([u64; 5]);

impl Default for Windows {
    fn default() -> Self {
        Self(Window::ALL.map(|window| milliseconds(window.duration())))
    }
}

impl Windows {
    pub(crate) fn size(self, window: Window) -> u64 {
        self.0[window.index()]
    }

    pub(crate) fn set(&mut self, window: Window, size: Duration) {
        self.0[window.index()] = milliseconds(size).max(1);
    }

    /// The largest window of the rules, or zero without rules.
    pub(crate) fn longest(self, rules: &[Rule]) -> u64 {
        rules
            .iter()
            .map(|rule| self.size(rule.window))
            .max()
            .unwrap_or(0)
    }
}

/// A time in milliseconds, the unit of the counters.
pub(crate) fn milliseconds(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}
