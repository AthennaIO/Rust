//! Based on `ExceptionTest` and `ErrorTest` of the Node.js version.

use std::error::Error as _;
use std::io;

use athenna_common::prelude::*;

/// A library that knows nothing about Athenna and has values of its own.
mod library {
    #[derive(Debug, thiserror::Error)]
    #[error("card declined")]
    pub struct Error {
        pub decline_code: &'static str,
    }

    pub fn charge() -> Result<(), Error> {
        Err(Error {
            decline_code: "insufficient_funds",
        })
    }
}

#[derive(Debug, Error, Exception)]
enum RecorderError {
    #[error("it is already recording in every room")]
    #[exception(status = 429, help = "Try again when a meeting ends.")]
    Full,

    #[error("the reader {reader} did not answer")]
    #[exception(
        status = 503,
        code = "E_READER_UNAVAILABLE",
        help = "Is {reader} running?"
    )]
    ReaderUnavailable {
        reader: String,
        #[exception(other_infos)]
        response: Value,
    },

    #[error("the file {0} is wrong")]
    #[exception(status = 422, help = "Send {0} again, not {{0}}.")]
    WrongFile(String, #[exception(details)] Vec<&'static str>),

    #[error("the disk failed")]
    Disk(#[from] io::Error),
}

#[derive(Debug, Error, Exception)]
#[error("there is no time left")]
#[exception(status = 409)]
struct NoTimeLeftException;

fn fail(error: RecorderError) -> Exception {
    Exception::from(error)
}

#[test]
fn creates_an_exception_with_only_a_message() {
    let json = Exception::new("My custom instance error").to_json();

    assert_eq!(
        json,
        json!({
            "status": 500,
            "code": "E_INTERNAL_SERVER",
            "name": "Exception",
            "message": "My custom instance error",
        })
    );
}

#[test]
fn keeps_what_each_case_of_the_enum_says() {
    let exception = fail(RecorderError::Full);

    assert_eq!(exception.status, 429);
    assert_eq!(exception.code, "E_RECORDER_FULL");
    assert_eq!(exception.name, "RecorderError");
    assert_eq!(exception.message, "it is already recording in every room");
    assert_eq!(
        exception.help.as_deref(),
        Some("Try again when a meeting ends.")
    );
    assert!(matches!(exception.original(), Some(RecorderError::Full)));
}

#[test]
fn sends_the_fields_of_the_error() {
    let exception = fail(RecorderError::ReaderUnavailable {
        reader: "exams".to_string(),
        response: json!({ "status": 502 }),
    });

    assert_eq!(exception.message, "the reader exams did not answer");
    assert_eq!(exception.code, "E_READER_UNAVAILABLE");
    assert_eq!(exception.help.as_deref(), Some("Is exams running?"));
    assert_eq!(exception.to_json()["other_infos"], json!({ "status": 502 }));

    let exception = fail(RecorderError::WrongFile(
        "a.pdf".to_string(),
        vec!["too large"],
    ));

    assert_eq!(exception.details, ["too large"]);
    assert_eq!(
        exception.help.as_deref(),
        Some("Send a.pdf again, not {0}.")
    );
}

#[test]
fn an_error_of_the_standard_library_is_named_error() {
    let exception = Exception::from(io::Error::other("no space"));
    let number = Exception::from("x".parse::<u8>().unwrap_err());

    assert_eq!(exception.name, "Error");
    assert_eq!(number.name, "ParseIntError");
}

#[test]
fn an_error_without_a_status_is_500() {
    let exception = fail(io::Error::other("no space").into());

    assert_eq!(exception.status, 500);
    assert_eq!(exception.code, "E_RECORDER_DISK");
    assert_eq!(exception.causes(), ["no space"]);
}

#[test]
fn describes_a_struct_too() {
    let exception = Exception::from(NoTimeLeftException);

    assert_eq!(
        (exception.status, exception.code.as_str()),
        (409, "E_NO_TIME_LEFT")
    );
}

#[test]
fn receives_the_errors_of_other_libraries() {
    fn pay() -> Result<()> {
        library::charge().with_status(402).with_code("E_PAYMENT")
    }

    let exception = pay().unwrap_err();
    let original = exception.original::<library::Error>().unwrap();

    assert_eq!(exception.status, 402);
    assert_eq!(exception.code, "E_PAYMENT");
    assert_eq!(exception.message, "card declined");
    assert_eq!(exception.name, "exception::Error");
    assert_eq!(original.decline_code, "insufficient_funds");
    assert!(exception.original::<io::Error>().is_none());
}

#[test]
fn a_new_message_does_not_lose_the_original_error() {
    let result: Result<()> = library::charge()
        .with_message("Use another card.")
        .with_help("Call us.");
    let exception = result.unwrap_err();

    assert_eq!(exception.message, "Use another card.");
    assert_eq!(exception.help.as_deref(), Some("Call us."));
    assert!(exception.original::<library::Error>().is_some());
}

#[test]
fn knows_the_line_where_the_error_happened() {
    let before = line!();
    let with_question_mark = || -> Result<()> {
        library::charge()?;
        Ok(())
    };
    let location = with_question_mark().unwrap_err().location;

    assert_eq!(location.line(), before + 2);
    assert!(location.file().ends_with("tests/exception.rs"));

    let error = library::charge().with_code("E").unwrap_err();
    assert_eq!(error.location.line(), line!() - 1);

    let error = Exception::new("failed");
    assert_eq!(error.location.line(), line!() - 1);
}

#[test]
fn only_the_log_has_the_line_and_the_causes() {
    let exception = fail(io::Error::other("no space").into());
    let log = exception.to_log();

    assert!(exception.to_json().get("location").is_none());
    assert!(exception.to_json().get("causes").is_none());
    assert!(
        log["location"]
            .as_str()
            .unwrap()
            .contains("tests/exception.rs:")
    );
    assert_eq!(log["causes"], json!(["no space"]));
}

#[test]
fn becomes_a_standard_error_and_comes_back() {
    let error = fail(io::Error::other("no space").into()).into_error();

    assert_eq!(error.to_string(), "the disk failed");
    assert_eq!(error.source().unwrap().to_string(), "no space");

    let exception = Exception::from(error);

    assert_eq!(exception.code, "E_RECORDER_DISK");
    assert!(exception.original::<RecorderError>().is_some());
}

#[test]
fn a_box_keeps_its_original_error() {
    let exception = Exception::from_box(Box::new(RecorderError::Full));

    assert_eq!(
        (exception.status, exception.code.as_str()),
        (429, "E_RECORDER_FULL")
    );
    assert!(exception.original::<RecorderError>().is_some());
}

#[test]
fn prints_everything_for_a_person_to_read() {
    let exception = fail(io::Error::other("no space").into()).help("Clean it.");
    let text = format!("{exception:?}");

    assert!(
        text.starts_with("E_RECORDER_DISK (500): the disk failed\n  at crates/common"),
        "{text}"
    );
    assert!(
        text.ends_with("\n  caused by: no space\n  help: Clean it."),
        "{text}"
    );
}

#[test]
fn is_small_so_the_successful_path_stays_fast() {
    assert_eq!(size_of::<Result<()>>(), size_of::<usize>());
}

#[test]
fn prettify_shows_everything_for_the_terminal() {
    Color::set_enabled(false);

    let exception = Exception::new("the port ({yellow} 3000) is in use")
        .code("E_PORT_IN_USE")
        .details(["the first", "the second"])
        .other_infos(json!({ "port": 3000 }))
        .help("Stop the other program.");
    let text = exception.prettify();
    let line = exception.location.to_string();

    assert_eq!(
        text,
        format!(
            " E_PORT_IN_USE \n\nthe port 3000 is in use\n\n DETAILS \n\nthe first\nthe second\n\n OTHER INFOS \n\n{{\n  \"port\": 3000\n}}\n\n HELP \n\n  Stop the other program.\n\n  -----\n\n  at {line}"
        )
    );

    let simple = Exception::new("no connection").prettify();

    assert!(
        simple.starts_with(" E_INTERNAL_SERVER \n\nno connection\n\n  -----\n\n  at "),
        "{simple}"
    );
}

#[test]
fn prettify_has_the_causes_and_the_colors() {
    #[derive(Debug, Error, Exception)]
    #[error("the age is not valid")]
    struct AgeError(#[from] std::num::ParseIntError);

    Color::set_enabled(true);

    let exception = Exception::from(AgeError("ten".parse::<u8>().unwrap_err()));
    let text = exception.prettify();

    assert!(
        text.contains(
            &Color::gray()
                .bold()
                .bg_red()
                .paint(format!(" {} ", exception.code))
        )
    );
    assert!(
        Color::remove_colors(&text).ends_with("caused by: invalid digit found in string"),
        "{text}"
    );
}

#[test]
fn a_clone_keeps_every_field_and_the_original_error() {
    let exception = Exception::from("x".parse::<u8>().unwrap_err())
        .status(422)
        .help("Send a number.");
    let clone = exception.clone();

    assert_eq!(clone.status, 422);
    assert_eq!(clone.message, exception.message);
    assert_eq!(clone.help.as_deref(), Some("Send a number."));
    assert!(clone.original::<std::num::ParseIntError>().is_some());
}

#[test]
fn a_replaced_message_keeps_the_original_one_in_the_causes() {
    let error = "ten"
        .parse::<u8>()
        .with_message("The age must be a number.")
        .unwrap_err();

    assert_eq!(error.message, "The age must be a number.");
    assert_eq!(error.causes(), ["invalid digit found in string"]);
    assert!(
        error
            .to_log()
            .to_string()
            .contains("invalid digit found in string")
    );
}

#[test]
fn the_error_of_rust_has_the_same_first_cause() {
    let error = "ten"
        .parse::<u8>()
        .with_message("The age must be a number.")
        .unwrap_err();
    let standard = error.into_error();

    assert_eq!(
        standard.source().map(ToString::to_string).as_deref(),
        Some("invalid digit found in string")
    );
}

#[test]
fn no_other_information_is_not_null_in_the_json() {
    let exception = Exception::new("payment failed").other_infos(None::<Value>);

    assert_eq!(exception.other_infos, None);
    assert!(exception.to_json().get("other_infos").is_none());
}
