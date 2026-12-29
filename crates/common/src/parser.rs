use std::time::Duration;

use crate::CommonError;

mod data;
mod database;
mod text;
mod web;

pub use database::ConnectionObject;
pub use web::HtmlElement;

const SECOND: f64 = 1000.0;
const MINUTE: f64 = 60.0 * SECOND;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;
const WEEK: f64 = 7.0 * DAY;
/// The average, because of the leap years.
const YEAR: f64 = 365.25 * DAY;

/// Convert a value from one format to another.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// # fn main() -> Result<()> {
/// assert_eq!(Parser::time_to_ms("1h")?, 3_600_000);
/// assert_eq!(Parser::ms_to_time(3_600_000), "1h");
/// # Ok(())
/// # }
/// ```
pub struct Parser;

/// Time written by a person, such as `30s`, `15m`, `2h` or `1d`.
///
/// The units are `ms`, `s`, `m`, `h`, `d`, `w` and `y`, and their names in English:
/// `2 days`. A number without a unit is in milliseconds. In the code, prefer
/// [`2.days()`](crate::Time): the compiler finds the mistakes.
impl Parser {
    /// Read a time as a `Duration`, which is what everything in Rust that waits asks for.
    ///
    /// # Errors
    ///
    /// Fails when the text is not a time, or when it is negative.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// assert_eq!(Parser::time_to_duration("15m")?, 15.minutes());
    /// assert!(Parser::time_to_duration("soon").is_err());
    /// # Ok(())
    /// # }
    /// ```
    pub fn time_to_duration(text: &str) -> Result<Duration, CommonError> {
        let milliseconds = Self::time_to_ms(text)?;
        let milliseconds =
            u64::try_from(milliseconds).map_err(|_| CommonError::InvalidTime(text.to_string()))?;

        Ok(Duration::from_millis(milliseconds))
    }

    /// Read a time as milliseconds. It may be negative, for a time in the past.
    ///
    /// # Errors
    ///
    /// Fails when the text is not a time.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// assert_eq!(Parser::time_to_ms("2 days")?, 172_800_000);
    /// assert_eq!(Parser::time_to_ms("-10h")?, -36_000_000);
    /// # Ok(())
    /// # }
    /// ```
    pub fn time_to_ms(text: &str) -> Result<i64, CommonError> {
        read_time(text).ok_or_else(|| CommonError::InvalidTime(text.to_string()))
    }

    /// Read a time as seconds. A part of a second counts as a whole one.
    ///
    /// # Errors
    ///
    /// Fails when the text is not a time.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// assert_eq!(Parser::time_to_seconds("1d")?, 86_400);
    /// assert_eq!(Parser::time_to_seconds("500ms")?, 1);
    /// # Ok(())
    /// # }
    /// ```
    pub fn time_to_seconds(text: &str) -> Result<i64, CommonError> {
        let milliseconds = Self::time_to_ms(text)?;

        // A positive time is rounded up, because it is usually how long to keep something.
        // As 0, a cache may refuse it or keep it forever. A negative one goes to zero, as
        // integer division does.
        Ok(milliseconds / 1000 + i64::from(milliseconds % 1000 > 0))
    }

    /// Write milliseconds as a short time, with only the largest unit.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::ms_to_time(86_400_000), "1d");
    /// assert_eq!(Parser::ms_to_time(90_000), "2m");
    /// ```
    pub fn ms_to_time(milliseconds: i64) -> String {
        let (number, unit) = largest_unit(milliseconds);

        format!("{number}{}", unit.short)
    }

    /// Write milliseconds as a time with the unit in words, such as `2 days`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::ms_to_long_time(172_800_000), "2 days");
    /// assert_eq!(Parser::ms_to_long_time(60_000), "1 minute");
    /// ```
    pub fn ms_to_long_time(milliseconds: i64) -> String {
        let (number, unit) = largest_unit(milliseconds);
        let plural = if unit.has_plural && number.abs() != 1 {
            "s"
        } else {
            ""
        };

        format!("{number} {}{plural}", unit.long)
    }

    /// Write seconds as a short time, with only the largest unit.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::seconds_to_time(36_000), "10h");
    /// ```
    pub fn seconds_to_time(seconds: i64) -> String {
        Self::ms_to_time(seconds.saturating_mul(1000))
    }

    /// Write seconds as a time with the unit in words, such as `10 hours`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::seconds_to_long_time(36_000), "10 hours");
    /// ```
    pub fn seconds_to_long_time(seconds: i64) -> String {
        Self::ms_to_long_time(seconds.saturating_mul(1000))
    }
}

fn read_time(text: &str) -> Option<i64> {
    let is_unit = |character: char| character.is_ascii_alphabetic() || character == ' ';
    let (number, unit) = text.split_at(text.find(is_unit).unwrap_or(text.len()));
    let is_number =
        number.ends_with(|character: char| character.is_ascii_digit()) && !number.starts_with('+');
    let milliseconds = match unit.trim_start_matches(' ').to_ascii_lowercase().as_str() {
        "" | "ms" | "msec" | "msecs" | "millisecond" | "milliseconds" => 1.0,
        "s" | "sec" | "secs" | "second" | "seconds" => SECOND,
        "m" | "min" | "mins" | "minute" | "minutes" => MINUTE,
        "h" | "hr" | "hrs" | "hour" | "hours" => HOUR,
        "d" | "day" | "days" => DAY,
        "w" | "week" | "weeks" => WEEK,
        "y" | "yr" | "yrs" | "year" | "years" => YEAR,
        _ => return None,
    };
    let time = is_number.then(|| number.parse::<f64>().ok())?? * milliseconds;

    (time.abs() < i64::MAX as f64).then(|| time.round() as i64)
}

struct Unit {
    short: &'static str,
    long: &'static str,
    has_plural: bool,
}

/// Find the largest unit that fits, and how many of it there are.
fn largest_unit(milliseconds: i64) -> (i64, Unit) {
    let units = [
        (DAY, "d", "day"),
        (HOUR, "h", "hour"),
        (MINUTE, "m", "minute"),
        (SECOND, "s", "second"),
    ];

    for (size, short, long) in units {
        if milliseconds.unsigned_abs() >= size as u64 {
            let number = (milliseconds as f64 / size).round() as i64;

            return (
                number,
                Unit {
                    short,
                    long,
                    has_plural: true,
                },
            );
        }
    }

    (
        milliseconds,
        Unit {
            short: "ms",
            long: "ms",
            has_plural: false,
        },
    )
}
