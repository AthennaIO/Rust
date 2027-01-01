# Error Handling

> **TL;DR** Return `Result`, use `?`, and almost any error becomes an `Exception` with a
> status, a code and a help text. For the errors of your own domain, write an enum with
> `#[derive(Error)]` and `#[derive(Exception)]`.

- [Introduction](#introduction)
- [The Result Type](#the-result-type)
- [Defining Your Own Errors](#defining-your-own-errors)
    - [Status, Code and Help](#status-code-and-help)
    - [Sending the Fields of an Error](#sending-the-fields-of-an-error)
    - [Errors That Wrap Other Errors](#errors-that-wrap-other-errors)
    - [Errors as Structs](#errors-as-structs)
- [Errors in One Place](#errors-in-one-place)
- [Errors of Other Libraries](#errors-of-other-libraries)
    - [Adding Context](#adding-context)
    - [Boxed Errors](#boxed-errors)
- [Inspecting Errors](#inspecting-errors)
    - [Reading the Original Error](#reading-the-original-error)
- [Showing Errors](#showing-errors)
    - [JSON](#json)
    - [Logs](#logs)
    - [The Terminal](#the-terminal)
- [When a Library Needs a Standard Error](#when-a-library-needs-a-standard-error)

## Introduction

Rust already has a good answer for errors: `Result`, the `?` operator, and an enum with
what can go wrong. Athenna keeps all of it, and adds `Exception`: an error with what your
application needs to answer and to investigate, such as an HTTP status, a code and a help
text.

Almost any error becomes an `Exception` with `?`, including the errors of other libraries:

```rust
use athenna::prelude::*;

fn read_age(text: &str) -> Result<u8> {
    let age = text.parse::<u8>()?;

    if age < 18 {
        return Err(Exception::new("you must be 18 or older").status(422));
    }

    Ok(age)
}

assert_eq!(read_age("30")?, 30);
assert_eq!(read_age("16").unwrap_err().status, 422);
assert_eq!(read_age("ten").unwrap_err().status, 500);
# Ok::<(), Exception>(())
```

## The Result Type

The `Result` of the prelude is the `Result` of Rust, with `Exception` as its error. You
may still name another error when a function returns one of its own:

```rust
# use athenna::prelude::*;
use std::num::ParseIntError;

fn parse(text: &str) -> Result<u8, ParseIntError> {
    text.parse()
}

fn read_age(text: &str) -> Result<u8> {
    Ok(parse(text)?)
}

assert_eq!(read_age("30")?, 30);
# Ok::<(), Exception>(())
```

You may also return `Result<()>` from `main`. When it fails, Rust prints the error with
its code, its status and the line where it happened.

## Defining Your Own Errors

Each part of your application may have an enum with what can go wrong. `#[derive(Error)]`
writes the message of each case, and `#[derive(Exception)]` adds the status, the code and
the help text.

`#[derive(Error)]` comes from [thiserror](https://docs.rs/thiserror), so add it to the
`Cargo.toml` of your project too:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["common"] }
thiserror = "2"
```

Then write your enum. It stays a normal Rust enum, so `match` still works, and `?` or
`.into()` turns each case into an `Exception`:

```rust
# use athenna::prelude::*;
#[derive(Debug, Error, Exception)]
pub enum BookingError {
    #[error("this time is already taken")]
    #[exception(status = 409, help = "Choose another time.")]
    TimeTaken,

    #[error("the calendar {name} did not answer")]
    #[exception(status = 503)]
    CalendarDown { name: String },
}

fn book(time: &str) -> Result<String> {
    if time == "10:00" {
        return Err(BookingError::TimeTaken.into());
    }

    Ok(format!("booked at {time}"))
}

let exception = book("10:00").unwrap_err();

assert_eq!(exception.status, 409);
assert_eq!(exception.code, "E_BOOKING_TIME_TAKEN");
assert_eq!(exception.name, "BookingError");
assert_eq!(exception.message, "this time is already taken");
assert_eq!(exception.help.as_deref(), Some("Choose another time."));
assert!(matches!(exception.original(), Some(BookingError::TimeTaken)));
```

### Status, Code and Help

Each case may have these options in `#[exception(...)]`. All of them are optional:

| Option | Means | Default |
| --- | --- | --- |
| `status = 409` | The HTTP status, from 400 to 599 | `500` |
| `code = "E_CALENDAR"` | A fixed text that identifies the problem | The names of the enum and of the case |
| `help = "..."` | How to solve the problem | None |

The default code drops the word `Error` or `Exception` from the end of each name, so
`BookingError::TimeTaken` is `E_BOOKING_TIME_TAKEN`. A status out of 400 to 599 does not
compile.

Like the message, the help may use the fields of the case. In a tuple, `{0}` is the first
field, and `{{0}}` is the text `{0}` itself:

```rust
# use athenna::prelude::*;
#[derive(Debug, Error, Exception)]
pub enum UploadError {
    #[error("the file {0} is too large")]
    #[exception(status = 413, code = "E_TOO_LARGE", help = "Send {0} with less than {1} MB.")]
    TooLarge(String, u32),
}

let exception = Exception::from(UploadError::TooLarge("photo.png".to_string(), 5));

assert_eq!(exception.code, "E_TOO_LARGE");
assert_eq!(exception.help.as_deref(), Some("Send photo.png with less than 5 MB."));
```

### Sending the Fields of an Error

A field marked with `#[exception(details)]` goes to the details of the `Exception`, and
one marked with `#[exception(other_infos)]` goes to its other information. A list becomes
one detail for each item:

```rust
# use athenna::prelude::*;
#[derive(Debug, Error, Exception)]
pub enum SignupError {
    #[error("the form is not valid")]
    #[exception(status = 422)]
    InvalidForm {
        #[exception(details)]
        problems: Vec<String>,
    },

    #[error("the mail service did not answer")]
    #[exception(status = 503)]
    MailDown {
        #[exception(other_infos)]
        response: Value,
    },
}

let problems = vec!["the name is required".to_string()];
let exception = Exception::from(SignupError::InvalidForm { problems });

assert_eq!(exception.details, ["the name is required"]);

let response = json!({ "status": 502 });
let exception = Exception::from(SignupError::MailDown { response });

assert_eq!(exception.other_infos, Some(json!({ "status": 502 })));
```

> [!WARNING]
> The other information goes to your logs and to `to_json()`. Don't put passwords or keys
> there, or wrap them in a [Secret](secrets.md), which is written as `***`.

### Errors That Wrap Other Errors

With `#[from]` of thiserror, `?` turns the error of a library into a case of your enum. The
`Exception` keeps the message of the library in its causes:

```rust
# use athenna::prelude::*;
use std::num::ParseIntError;

#[derive(Debug, Error, Exception)]
pub enum ProfileError {
    #[error("the age is not valid")]
    #[exception(status = 422)]
    InvalidAge(#[from] ParseIntError),
}

fn read_age(text: &str) -> Result<u8, ProfileError> {
    Ok(text.parse::<u8>()?)
}

let exception = Exception::from(read_age("ten").unwrap_err());

assert_eq!(exception.message, "the age is not valid");
assert_eq!(exception.causes(), ["invalid digit found in string"]);
```

### Errors as Structs

An error with only one case may be a struct. Its code is its own name:

```rust
# use athenna::prelude::*;
#[derive(Debug, Error, Exception)]
#[error("there is no time left")]
#[exception(status = 409)]
pub struct NoTimeLeftError;

let exception = Exception::from(NoTimeLeftError);

assert_eq!(exception.code, "E_NO_TIME_LEFT");
```

`#[derive(Exception)]` does not work with a generic type, such as `MyError<T>`. A case
with `#[cfg(feature = "...")]` keeps it, so it only exists with that feature.

## Errors in One Place

When an error happens in only one place, you don't need an enum. You may create an
`Exception` with `Exception::new()` and change it with its builder methods:

```rust
# use athenna::prelude::*;
let exception = Exception::new("the coupon has expired")
    .status(422)
    .code("E_COUPON_EXPIRED")
    .help("Use another coupon.")
    .details(["the coupon ended on 2026-12-01"])
    .other_infos(json!({ "coupon": "WELCOME" }));

assert_eq!(exception.status, 422);
assert_eq!(exception.name, "Exception");
assert_eq!(exception.details, ["the coupon ended on 2026-12-01"]);
```

These methods work on any `Exception`, including the ones that come from `?`:

| Method | What it does |
| --- | --- |
| `Exception::new(message)` | Creates an error with the status 500 and the code `E_INTERNAL_SERVER` |
| `.status(status)` | Changes the HTTP status |
| `.code(code)` | Changes the code that identifies the problem |
| `.message(message)` | Changes the message, and keeps the original error |
| `.help(help)` | Says how to solve the problem |
| `.details(list)` | Lists each part of the problem, such as the fields of a form that are wrong |
| `.other_infos(value)` | Adds anything else that helps to investigate, such as the answer of an API |

`details()` and `other_infos()` accept anything that becomes JSON. A value that cannot
become JSON is left out.

## Errors of Other Libraries

Any error that implements `std::error::Error`, `Send` and `Sync` becomes an `Exception`
with `?`. It keeps the message, and its status is 500:

```rust
# use athenna::prelude::*;
fn read_age(text: &str) -> Result<u8> {
    Ok(text.parse::<u8>()?)
}

let exception = read_age("ten").unwrap_err();

assert_eq!(exception.status, 500);
assert_eq!(exception.name, "ParseIntError");
assert_eq!(exception.message, "invalid digit found in string");
```

The `name` is the type of the error. When a library calls its type only `Error`, the name
of the library comes first, such as `reqwest::Error`.

The helpers of Athenna fail with errors that already have a code, and often a help text:

```rust
# use athenna::prelude::*;
fn timeout(text: &str) -> Result<i64> {
    Ok(Parser::time_to_ms(text)?)
}

let exception = timeout("soon").unwrap_err();

assert_eq!(exception.code, "E_COMMON_INVALID_TIME");
assert_eq!(
    exception.help.as_deref(),
    Some("Write a number and a unit, such as 30s, 15m, 2h or 1d.")
);
```

### Adding Context

You may add information to an error in the same line where it may happen. These methods
work with any `Result` that `?` converts, including the ones from other libraries, and they
return a `Result` with an `Exception`:

```rust
# use athenna::prelude::*;
fn read_age(text: &str) -> Result<u8> {
    text.parse::<u8>()
        .with_status(422)
        .with_code("E_INVALID_AGE")
        .with_message("The age must be a number.")
        .with_help("Use only digits.")
}

let exception = read_age("ten").unwrap_err();

assert_eq!(exception.status, 422);
assert_eq!(exception.code, "E_INVALID_AGE");
assert_eq!(exception.message, "The age must be a number.");
assert_eq!(exception.help.as_deref(), Some("Use only digits."));
assert_eq!(exception.causes(), ["invalid digit found in string"]);
```

| Method | What it does |
| --- | --- |
| `.with_exception()` | Turns the error into an `Exception`, without changing anything else |
| `.with_status(status)` | Chooses the HTTP status |
| `.with_code(code)` | Chooses the code |
| `.with_message(message)` | Replaces the message. The message of the library becomes the first cause |
| `.with_help(help)` | Says how to solve the problem |

They come from the trait `WithException`, which the prelude brings.

### Boxed Errors

Some libraries return their errors inside a `Box`. `?` cannot convert a boxed error, so
convert it with `Exception::from_box()`, inside a closure so the `location` is your line:

```rust
# use athenna::prelude::*;
type BoxedError = Box<dyn std::error::Error + Send + Sync>;

fn library() -> Result<(), BoxedError> {
    Err("no connection".into())
}

fn connect() -> Result<()> {
    library().map_err(|error| Exception::from_box(error))
}

assert_eq!(connect().unwrap_err().message, "no connection");
```

## Inspecting Errors

You may read the fields of an `Exception` directly, and change them too:

```rust
# use athenna::prelude::*;
let mut exception = Exception::new("user not found");

exception.status = 404;

assert_eq!(exception.status, 404);
assert_eq!(exception.code, "E_INTERNAL_SERVER");
```

These are its fields:

| Field | Has |
| --- | --- |
| `status` | The HTTP status. It is 500 when nobody chose one |
| `code` | A fixed text that identifies the problem, such as `E_BOOKING_TIME_TAKEN` |
| `name` | The type of the original error, such as `BookingError`. It is `Exception` without one, and `Error` for a boxed one |
| `message` | What happened |
| `help` | How to solve the problem, or `None` |
| `details` | Each part of the problem, as a list of JSON values |
| `other_infos` | Anything else that helps to investigate, as JSON, or `None` |
| `location` | The line of code where the error became an `Exception`, usually the one with `?` |

The `location` takes the place of the stack trace of other languages. These methods give
you the rest:

| Method | Returns |
| --- | --- |
| `original::<E>()` | The original error, when it has the type `E` |
| `causes()` | The messages of the errors that caused this one, the closest first |
| `to_json()` | The error as JSON, to answer who uses the application |
| `to_log()` | The error as JSON with the location and the causes, to write in a log |
| `prettify()` | The error with colors, to show in the terminal |
| `into_error()` | The error as a `std::error::Error` |
| `to_string()` | The message |
| `clone()` | A copy, with the original error inside |

### Reading the Original Error

An `Exception` keeps the original error inside, with its own type and values. You may get
it back with `original()`, which is `None` when the type is another one:

```rust
# use athenna::prelude::*;
use std::num::{IntErrorKind, ParseIntError};

let exception = Exception::from("".parse::<u8>().unwrap_err());
let original = exception.original::<ParseIntError>();

assert_eq!(original.map(ParseIntError::kind), Some(&IntErrorKind::Empty));
assert!(exception.original::<std::io::Error>().is_none());
```

## Showing Errors

A status of 500 or more means that something broke in your application. Its message may
tell how your application works inside, so it is for your logs, not for who uses your
application.

The methods below never hide anything because of the status. Check the status yourself
before you show an error to who uses your application. For how much the errors of the
server tell, see [Debug Mode](../../config/guide/configuration.md#debug-mode).

### JSON

`to_json()` writes the error as JSON. `help` and `other_infos` only appear when they are not
`None`, `details` only when it is not empty, and the location and the causes never do:

```rust
# use athenna::prelude::*;
let exception = Exception::new("the coupon has expired")
    .status(422)
    .code("E_COUPON_EXPIRED")
    .help("Use another coupon.")
    .other_infos(json!({ "coupon": "WELCOME" }));

assert_eq!(
    exception.to_json(),
    json!({
        "status": 422,
        "code": "E_COUPON_EXPIRED",
        "name": "Exception",
        "message": "the coupon has expired",
        "help": "Use another coupon.",
        "other_infos": { "coupon": "WELCOME" },
    })
);
```

### Logs

`to_log()` adds the location and the causes to `to_json()`. It shows how your application
works inside, so only write it to your logs:

```rust
# use athenna::prelude::*;
let log = Exception::new("no connection").to_log();

assert_eq!(log["message"], "no connection");
assert!(log["location"].is_string());
```

When a test or `main` fails, Rust prints the error with `{:?}`. It has the code, the
status, the message and the location, then the causes, the details, the other information
and the help:

```rust
# use athenna::prelude::*;
let exception = Exception::new("no connection")
    .status(503)
    .help("Check if the database is running.");
let text = format!("{exception:?}");

assert!(text.starts_with("E_INTERNAL_SERVER (503): no connection\n  at "));
assert!(text.ends_with("\n  help: Check if the database is running."));
```

### The Terminal

`prettify()` writes the code, the message, the details, the other information, the help,
the location and the causes with colors, to show in the terminal. The message and the help
may paint words with the templates of [Colors](colors.md), such as `({yellow} 3000)`:

```rust
# use athenna::prelude::*;
let exception = Exception::new("the port ({yellow} 3000) is in use")
    .code("E_PORT_IN_USE")
    .help("Stop the other program, or change the PORT.");

eprintln!("{}", exception.prettify());
```

## When a Library Needs a Standard Error

`Exception` is not a `std::error::Error`: if it were, Rust would not let `?` convert
every other error into it. When a library asks for one, use `into_error()`. Converting it
back gives the same `Exception`:

```rust
# use athenna::prelude::*;
let error = Exception::new("no connection").status(503).into_error();

assert_eq!(error.to_string(), "no connection");

let exception = Exception::from(error);

assert_eq!(exception.status, 503);
```
