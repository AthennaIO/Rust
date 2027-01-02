# Dates and Time

> **TL;DR** Read the time of now with `Clock::now()`, a `Timestamp`, and move it in a test
> with `Clock::travel(25.hours())`. Write amounts of time as a person says them, as
> `5.seconds()`, and read them from texts such as `15m`.

- [Introduction](#introduction)
- [The Time of Now](#the-time-of-now)
    - [Dates and Time Zones](#dates-and-time-zones)
    - [Testing](#testing)
- [Amounts of Time](#amounts-of-time)
    - [Any Kind of Number](#any-kind-of-number)
- [Reading a Time From Text](#reading-a-time-from-text)
- [Writing a Time as Text](#writing-a-time-as-text)

## Introduction

Rust measures an amount of time with `Duration`, which is what everything that waits asks
for, such as a timeout or the life of a cache entry. Athenna lets you write one as a person
says it, and the prelude brings `Duration` with these methods:

```rust
use athenna::prelude::*;

let timeout = 30.seconds();
let ttl = 1.hours() + 30.minutes();

assert_eq!(timeout, Duration::from_secs(30));
assert_eq!(ttl, 90.minutes());
```

A `Duration` is what `sleep()`, `Timeout` and `Retry` take, as in `sleep(5.seconds()).await`.
See [Concurrency](concurrency.md).

For a moment in time, such as when a user was created, Athenna uses the types of
[jiff](https://docs.rs/jiff), which `athenna::time` brings: no other dependency is needed.

## The Time of Now

`Clock::now()` returns the time of now as a `Timestamp`, a moment that is the same in every
time zone. It is the type of a column such as `created_at`, and a `Duration` may be added to
it:

```rust
# use athenna::prelude::*;
let trial_ends_at = Clock::now() + 30.days();

assert!(trial_ends_at > Clock::now());
```

Always read the time with `Clock::now()`, not with `Timestamp::now()` or `SystemTime::now()`,
so your [tests](#testing) may move it. It keeps the time to the microsecond, as PostgreSQL
does, so a time that a column kept is equal to the one your code wrote.

### Dates and Time Zones

A `Timestamp` has no time zone. To show a time to a person, or to find the day in their
city, convert it with `in_tz`:

```rust
# use athenna::prelude::*;
use athenna::time::civil::date;

let launch: Timestamp = "2026-10-05T19:30:00Z".parse()?;
let in_sao_paulo = launch.in_tz("America/Sao_Paulo")?;

assert_eq!(in_sao_paulo.date(), date(2026, 10, 5));
assert_eq!(in_sao_paulo.strftime("%H:%M").to_string(), "16:30");
# Ok::<(), athenna::time::Error>(())
```

`athenna::time` has the other types of jiff too, such as `ZonedDateTime` for a moment in a
time zone and `civil::Date` for a day without a time. Their
[documentation](https://docs.rs/jiff) shows what each one does.

### Testing

With the feature `test`, a test may move the clock instead of waiting. After a travel, the
time stands still until the test travels again or goes back:

```rust standalone_crate
# use athenna::prelude::*;
let expires_at = Clock::now() + 1.days();

Clock::travel(25.hours());

assert!(Clock::now() > expires_at);
```

| Method | What it does |
| --- | --- |
| `Clock::travel(25.hours())` | Moves the clock forward, and stops it there. Two travels add up |
| `Clock::travel_to(time)` | Moves the clock to a `Timestamp`, in the past too, and stops it there |
| `Clock::freeze()` | Stops the clock where it is |
| `Clock::travel_back()` | Gives back the time of the computer |

`Mock::restore_all()` gives back the time of the computer too. Each test of nextest runs in
a process of its own, so the travel of one test never reaches another.

## Amounts of Time

These methods read a number in a unit, and return a `Duration`:

| Method | Result |
| --- | --- |
| `500.milliseconds()` | `Duration::from_millis(500)` |
| `30.seconds()` | `Duration::from_secs(30)` |
| `2.minutes()` | `120.seconds()` |
| `2.hours()` | `120.minutes()` |
| `1.days()` | `24.hours()` |
| `1.weeks()` | `7.days()` |
| `1.5.hours()` | `90.minutes()` |

Two of them may be added, subtracted and compared, as any `Duration`:

```rust
# use athenna::prelude::*;
# assert_eq!(500.milliseconds(), Duration::from_millis(500));
# assert_eq!(30.seconds(), Duration::from_secs(30));
# assert_eq!(2.minutes(), 120.seconds());
# assert_eq!(2.hours(), 120.minutes());
# assert_eq!(1.days(), 24.hours());
# assert_eq!(1.weeks(), 7.days());
# assert_eq!(1.5.hours(), 90.minutes());
assert_eq!(1.seconds() + 100.milliseconds(), 1100.milliseconds());
assert_eq!(1.hours() - 15.minutes(), 45.minutes());
assert!(2.days() > 47.hours());
```

The methods come from the trait `Time`. The prelude imports only its methods, so the name
`Time` stays free for your own types.

> [!WARNING]
> A day is always 24 hours. Don't use `days()` to find the same time on another day: where
> the clock changes in summer, a day may have 23 or 25 hours.

### Any Kind of Number

The methods work on `u8`, `u16`, `u32`, `u64`, `usize`, `i32`, `i64` and `f64`, so a
number from a query or the length of a list works as it is:

```rust
# use athenna::prelude::*;
let from_a_query: i64 = 30;
let attempts = vec!["Ana", "Bia"].len();

assert_eq!(from_a_query.seconds(), 30.seconds());
assert_eq!(attempts.minutes(), 2.minutes());
assert_eq!(0.01.minutes(), 600.milliseconds());
```

Other types, such as `i16` or `f32`, need a conversion first, such as `f64::from(value)`.

A number may come from a calculation or from a user, so these methods never stop your
application. A negative number and `NaN` are no time at all, and a number that is too
large gives the longest time it can:

```rust
# use athenna::prelude::*;
assert_eq!((-1).seconds(), Duration::ZERO);
assert_eq!((-0.5).days(), Duration::ZERO);
assert_eq!(f64::NAN.seconds(), Duration::ZERO);
assert_eq!(f64::INFINITY.seconds(), Duration::MAX);
assert_eq!(u64::MAX.weeks(), Duration::from_secs(u64::MAX));
```

## Reading a Time From Text

A configuration or a request may carry a time as a text, such as `15m`.
`Parser::time_to_duration()` reads it:

```rust
# use athenna::prelude::*;
let ttl = Parser::time_to_duration("15m")?;

assert_eq!(ttl, 15.minutes());
# Ok::<(), Exception>(())
```

The units are `ms`, `s`, `m`, `h`, `d`, `w` and `y`, and their names in English, such as
`2 days` or `1 hour`. A number without a unit is in milliseconds, and a year is 365.25
days, the average with the leap years:

| Method | Result |
| --- | --- |
| `Parser::time_to_duration("15m")` | `Ok(15.minutes())` |
| `Parser::time_to_duration("1.5h")` | `Ok(90.minutes())` |
| `Parser::time_to_ms("2 days")` | `Ok(172_800_000)` |
| `Parser::time_to_ms("1 year")` | `Ok(31_557_600_000)` |
| `Parser::time_to_ms("-10h")` | `Ok(-36_000_000)` |
| `Parser::time_to_ms("250")` | `Ok(250)` |
| `Parser::time_to_seconds("1d")` | `Ok(86_400)` |
| `Parser::time_to_seconds("500ms")` | `Ok(1)` |

A text that is not a time is an error:

```rust
# use athenna::prelude::*;
# assert_eq!(Parser::time_to_duration("15m")?, 15.minutes());
# assert_eq!(Parser::time_to_duration("1.5h")?, 90.minutes());
# assert_eq!(Parser::time_to_ms("2 days")?, 172_800_000);
# assert_eq!(Parser::time_to_ms("1 year")?, 31_557_600_000);
# assert_eq!(Parser::time_to_ms("-10h")?, -36_000_000);
# assert_eq!(Parser::time_to_ms("250")?, 250);
# assert_eq!(Parser::time_to_seconds("1d")?, 86_400);
# assert_eq!(Parser::time_to_seconds("500ms")?, 1);
let error = Parser::time_to_duration("15x").unwrap_err();

assert_eq!(error.to_string(), "`15x` is not a valid time");
assert!(Parser::time_to_duration("-10h").is_err());
assert!(Parser::time_to_duration("1h30m").is_err());
# Ok::<(), Exception>(())
```

`time_to_ms()` and `time_to_seconds()` accept a negative time, for a time in the past.
`time_to_duration()` refuses it, because a `Duration` is never negative. A text has one
number and one unit, so `1h30m` is an error too.

`time_to_seconds()` rounds up, so `500ms` is 1 second, never 0. A cache may refuse a time
of 0 seconds, or keep the entry forever.

## Writing a Time as Text

To show a time to a person, write it with its largest unit:

| Method | Result |
| --- | --- |
| `Parser::ms_to_time(86_400_000)` | `1d` |
| `Parser::ms_to_time(90_000)` | `2m` |
| `Parser::ms_to_time(-36_000_000)` | `-10h` |
| `Parser::ms_to_long_time(172_800_000)` | `2 days` |
| `Parser::ms_to_long_time(60_000)` | `1 minute` |
| `Parser::ms_to_long_time(500)` | `500 ms` |
| `Parser::seconds_to_time(36_000)` | `10h` |
| `Parser::seconds_to_long_time(36_000)` | `10 hours` |

To write a `Duration`, convert it to seconds or milliseconds first:

```rust
# use athenna::prelude::*;
# assert_eq!(Parser::ms_to_time(86_400_000), "1d");
# assert_eq!(Parser::ms_to_time(90_000), "2m");
# assert_eq!(Parser::ms_to_time(-36_000_000), "-10h");
# assert_eq!(Parser::ms_to_long_time(172_800_000), "2 days");
# assert_eq!(Parser::ms_to_long_time(60_000), "1 minute");
# assert_eq!(Parser::ms_to_long_time(500), "500 ms");
# assert_eq!(Parser::seconds_to_time(36_000), "10h");
# assert_eq!(Parser::seconds_to_long_time(36_000), "10 hours");
let ttl = 90.minutes();
let seconds = i64::try_from(ttl.as_secs())?;

assert_eq!(Parser::seconds_to_long_time(seconds), "2 hours");
# Ok::<(), Exception>(())
```

Only the largest unit is written, rounded, so 90 minutes is `2 hours` and 90 seconds is
`2m`. The largest unit is the day, so a year is written in days:

```rust
# use athenna::prelude::*;
assert_eq!(Parser::ms_to_long_time(31_557_600_000), "365 days");
```
