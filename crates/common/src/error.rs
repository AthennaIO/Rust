use std::time::Duration;

use thiserror::Error;

use crate::Exception;

/// What can go wrong in the helpers of this crate.
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum CommonError {
    /// A text is not one of the values of an enum.
    #[error("`{value}` is not one of: {allowed}")]
    #[exception(help = "Use one of: {allowed}.")]
    UnknownValue {
        /// The text that was received.
        value: String,
        /// The texts that the enum accepts, separated by commas.
        allowed: String,
    },

    /// A text is not an amount of time.
    #[error("`{0}` is not a valid time")]
    #[exception(help = "Write a number and a unit, such as 30s, 15m, 2h or 1d.")]
    InvalidTime(String),

    /// A text has no digits to read as a number.
    #[error("`{0}` is not a number")]
    #[exception(help = "Send a text with at least one digit.")]
    InvalidNumber(String),

    /// A text is not a size, such as `1.5MB`.
    #[error("`{0}` is not a valid size")]
    #[exception(help = "Write a number and a unit, such as 512KB or 1.5MB.")]
    InvalidSize(String),

    /// A text is not valid base64.
    #[error("the text is not valid base64")]
    InvalidBase64,

    /// A text is not valid in its format, such as JSON, YAML or CSV, or a value could
    /// not be written in it.
    #[error("invalid {format}: {reason}")]
    InvalidData {
        /// The format: `JSON`, `YAML` or `CSV`.
        format: &'static str,
        /// What is wrong, without the text itself.
        reason: String,
    },

    /// A database URL could not be read. The URL is not in the message, because it may
    /// have a password.
    #[error("the database URL is not valid")]
    #[exception(help = "Use the format protocol://user:password@host:port/database.")]
    InvalidDatabaseUrl,

    /// Something did not finish in time.
    #[error("it did not finish in {0:?}")]
    #[exception(status = 504, code = "E_TIMEOUT")]
    Timeout(Duration),

    /// A file does not exist, and there is no content to create it.
    #[error("the file `{0}` does not exist")]
    #[exception(help = "Check the path, or give the file a content to create it.")]
    NotFoundFile(String),

    /// A folder does not exist.
    #[error("the folder `{0}` does not exist")]
    #[exception(help = "Check the path, or create the folder first.")]
    NotFoundFolder(String),

    /// The system refused to read, write or run something.
    #[error("could not use `{path}`: {reason}")]
    Io {
        /// The file, the folder or the program.
        path: String,
        /// What kind of failure it was, such as `NotFound` or `PermissionDenied`.
        kind: std::io::ErrorKind,
        /// The message of the system.
        reason: String,
    },

    /// A command ended with an exit code that is not 0.
    ///
    /// Only the program is in the message: its arguments may have a secret.
    #[error("`{program}` failed {}", ended(*.exit_code))]
    #[exception(
        help = "Read `stderr` to know why. Use `.reject(false)` to receive the output of a command that fails."
    )]
    CommandFailed {
        /// The program, such as `git`.
        program: String,
        /// The exit code, or `None` when a signal stopped it.
        exit_code: Option<i32>,
        /// What the command wrote in its error output.
        stderr: String,
    },

    /// A pattern to find files is not valid, such as `**/[.rs`.
    #[error("`{0}` is not a valid pattern")]
    #[exception(help = "Use a pattern such as **/*.rs or **/*.{{yml,yaml}}.")]
    InvalidPattern(String),

    /// A request did not reach the server, or its answer did not arrive whole. `code` is
    /// the name of the failure, such as `ETIMEDOUT` or `ECONNREFUSED`. The URL has no query
    /// and no password, which may have secrets.
    #[cfg(feature = "http-client")]
    #[error("`{method} {url}` failed: {reason} ({code})")]
    HttpRequest {
        /// The method, such as `GET`.
        method: String,
        /// The URL, without its query.
        url: String,
        /// The name of the failure, such as `ETIMEDOUT`.
        code: String,
        /// What happened.
        reason: String,
    },

    /// The server answered with a status that is not a success, such as 404 or 500. The
    /// answer is inside it.
    #[cfg(feature = "http-client")]
    #[error("`{method} {url}` answered with the status {status}")]
    #[exception(
        help = "Read `response` inside the error, or use `.throw_http_errors(false)` to receive the answer."
    )]
    HttpStatus {
        /// The method, such as `GET`.
        method: String,
        /// The URL, without its query.
        url: String,
        /// The status, such as `404`.
        status: u16,
        /// The whole answer, with its body.
        response: Box<crate::ClientResponse>,
    },

    /// The path is not of the route. It does not repeat the path, which may have a token.
    #[error("the path does not have the parts of the route `{0}`")]
    #[exception(help = "Give a path with the parts of the route, such as /users/1 for /users/:id.")]
    RouteMatch(String),
}

impl CommonError {
    /// The error of the system for a path, keeping what kind of failure it was.
    pub(crate) fn io(path: &std::path::Path, error: &std::io::Error) -> Self {
        if error.kind() == std::io::ErrorKind::NotFound {
            return Self::Io {
                path: path.display().to_string(),
                kind: error.kind(),
                reason: "it does not exist".to_string(),
            };
        }

        Self::Io {
            path: path.display().to_string(),
            kind: error.kind(),
            reason: error.to_string(),
        }
    }
}

/// How a program ended, for the message of [`CommonError::CommandFailed`].
fn ended(exit_code: Option<i32>) -> String {
    match exit_code {
        Some(code) => format!("with the exit code {code}"),
        None => "because a signal stopped it".to_string(),
    }
}
