//! Tests of `Time`, and of the time in `Parser`.

use athenna_common::prelude::*;

#[test]
fn units_of_time() {
    assert_eq!(500.milliseconds(), Duration::from_millis(500));
    assert_eq!(1.seconds(), Duration::from_secs(1));
    assert_eq!(1.minutes(), 60.seconds());
    assert_eq!(1.hours(), 60.minutes());
    assert_eq!(1.days(), 24.hours());
    assert_eq!(1.weeks(), 7.days());
    assert_eq!(1.seconds() + 100.milliseconds(), 1100.milliseconds());
}

#[test]
fn any_kind_of_number() {
    let from_a_query: i64 = 30;
    let from_a_list = vec![1, 2].len();

    assert_eq!(from_a_query.seconds(), 30.seconds());
    assert_eq!(from_a_list.minutes(), 2.minutes());
    assert_eq!(0.01.minutes(), 600.milliseconds());
    assert_eq!(1.5.milliseconds(), Duration::from_micros(1500));
}

/// The number may come from a calculation or from outside, so it can never stop the
/// application.
#[test]
fn impossible_amounts() {
    assert_eq!((-1).seconds(), Duration::ZERO);
    assert_eq!((-0.5).days(), Duration::ZERO);
    assert_eq!(f64::NAN.seconds(), Duration::ZERO);
    assert_eq!(f64::INFINITY.seconds(), Duration::MAX);
    assert_eq!(u64::MAX.weeks(), Duration::from_secs(u64::MAX));
}

#[test]
fn text_to_milliseconds_and_back() {
    let to_ms = |text| Parser::time_to_ms(text).unwrap();

    assert_eq!(to_ms("2 days"), 172_800_000);
    assert_eq!(to_ms("1d"), 86_400_000);
    assert_eq!(to_ms("10h"), 36_000_000);
    assert_eq!(to_ms("-10h"), -36_000_000);
    assert_eq!(to_ms("1 year"), 31_557_600_000);
    assert_eq!(to_ms("-1 year"), -31_557_600_000);

    assert_eq!(Parser::ms_to_long_time(172_800_000), "2 days");
    assert_eq!(Parser::ms_to_time(86_400_000), "1d");
    assert_eq!(Parser::ms_to_time(36_000_000), "10h");
    assert_eq!(Parser::ms_to_time(-36_000_000), "-10h");
    assert_eq!(Parser::ms_to_long_time(31_557_600_000), "365 days");
    assert_eq!(Parser::ms_to_long_time(-31_557_600_000), "-365 days");
    assert_eq!(Parser::ms_to_long_time(500), "500 ms");

    // Node.js gives `-1s` and `-1 seconds`, but the positive one is `2s`.
    assert_eq!(Parser::ms_to_time(1500), "2s");
    assert_eq!(Parser::ms_to_time(-1500), "-2s");
    assert_eq!(Parser::ms_to_long_time(-1500), "-2 seconds");
}

#[test]
fn text_to_seconds_and_back() {
    let to_seconds = |text| Parser::time_to_seconds(text).unwrap();

    assert_eq!(to_seconds("2 days"), 172_800);
    assert_eq!(to_seconds("1d"), 86_400);
    assert_eq!(to_seconds("10h"), 36_000);
    assert_eq!(to_seconds("-10h"), -36_000);
    assert_eq!(to_seconds("1 year"), 31_557_600);
    assert_eq!(to_seconds("-1 year"), -31_557_600);
    assert_eq!(to_seconds("1ms"), 1);
    assert_eq!(to_seconds("0"), 0);

    assert_eq!(Parser::seconds_to_long_time(172_800), "2 days");
    assert_eq!(Parser::seconds_to_time(86_400), "1d");
    assert_eq!(Parser::seconds_to_time(36_000), "10h");
    assert_eq!(Parser::seconds_to_time(-36_000), "-10h");
    assert_eq!(Parser::seconds_to_long_time(31_557_600), "365 days");
    assert_eq!(Parser::seconds_to_long_time(-31_557_600), "-365 days");
}

#[test]
fn texts_that_are_not_a_time() {
    for text in [
        "", " ", "abc", "soon", "15x", "m", "1h30m", "1.2.3h", "5.", "+5m", "1e3", "١h",
    ] {
        assert!(Parser::time_to_ms(text).is_err(), "{text}");
        assert!(Parser::time_to_seconds(text).is_err(), "{text}");
    }

    assert_eq!(Parser::time_to_ms("0").unwrap(), 0);

    assert!(Parser::time_to_ms(&"9".repeat(40)).is_err());
    assert!(Parser::time_to_duration("-1h").is_err());
}

/// A wrong value in the configuration must be easy to find.
#[test]
fn a_wrong_time_points_to_the_line_that_read_it() {
    let read = || -> Result<Duration> { Ok(Parser::time_to_duration("15x")?) };
    let error = read().unwrap_err();

    assert_eq!(error.code, "E_COMMON_INVALID_TIME");
    assert_eq!(error.message, "`15x` is not a valid time");
    assert!(error.location.file().ends_with("tests/time.rs"));
}
