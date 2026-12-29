use athenna_common::{Error, Exception};

/// What can go wrong when `artisan` reads or runs a command.
///
/// No message has a value that was typed: a secret in the wrong place never reaches the
/// terminal or a log.
///
/// # Examples
///
/// ```
/// use athenna_artisan::ArtisanError;
///
/// let error = ArtisanError::UnknownCommand { name: "nope".to_string(), suggestion: None };
///
/// assert_eq!(error.to_string(), "unknown command `nope`");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum ArtisanError {
    /// No command has this name.
    #[error("unknown command `{name}`")]
    #[exception(
        code = "E_UNKNOWN_COMMAND",
        help = "Run `list <group>` or `--help` to see the commands. A command of another crate needs `use my_crate as _;` in the program."
    )]
    UnknownCommand {
        /// The name that was typed.
        name: String,
        /// A command with a close name.
        suggestion: Option<String>,
    },

    /// The arguments or the options of a command are not right.
    #[error("{message}")]
    #[exception(
        code = "E_INVALID_ARGUMENTS",
        help = "Run the command with `--help` to see what it takes."
    )]
    InvalidArguments {
        /// The command, when it was found.
        command: Option<String>,
        /// What is wrong, without the values.
        message: String,
    },

    /// Two commands of the project have the same name.
    #[error("two commands are named `{name}`: `{first}` and `{second}`")]
    #[exception(code = "E_DUPLICATED_COMMAND", help = "Rename one of them.")]
    DuplicatedCommand {
        /// The name of both.
        name: String,
        /// The path of the first struct.
        first: String,
        /// The path of the second struct.
        second: String,
    },

    /// The text given to `Artisan::call()` has a quote that is not closed.
    #[error("the text of the command has a quote that is not closed")]
    #[exception(
        code = "E_INVALID_ARGUMENTS",
        help = "Close the quote, or escape it with `\\`."
    )]
    UnclosedQuote,

    /// A step of `self.logger.task()` ended without `task.complete()` or `task.fail()`.
    #[error("the task `{title}` ended while it was still running")]
    #[exception(
        code = "E_RUNNING_TASK",
        help = "End each step of the task with `task.complete()` or `task.fail()`."
    )]
    RunningTask {
        /// The title of the step.
        title: String,
    },

    /// `Artisan::call_in_child()` has no binary of the application to run: it runs in a test
    /// that Cargo gave no binary, as a test of `src/`.
    #[error("there is no binary of the application to run the command")]
    #[exception(
        code = "E_NO_BINARY",
        help = "Give it with `.path()`, as `.path(env!(\"CARGO_BIN_EXE_app\"))` in a test of `tests/`."
    )]
    NoBinary,

    /// A route of `Artisan::route()` is not written right, or asks for a field it does not
    /// have.
    #[error("the route `{name}` is not valid: {message}")]
    #[exception(
        code = "E_INVALID_ROUTE",
        help = "Fix it where `Artisan::route()` is called."
    )]
    InvalidRoute {
        /// The name of the route.
        name: String,
        /// What is wrong.
        message: String,
    },

    /// `key:generate` found a key in `.env`, and `--force` was not given.
    #[error("the application key is already set")]
    #[exception(
        code = "E_KEY_ALREADY_SET",
        help = "Give `--force` to replace it. Copy the old key to `APP_PREVIOUS_KEYS` first, so what it encrypted can still be read."
    )]
    KeyAlreadySet,

    /// A question of `self.prompt` has no answer: there is no terminal, the input ended, and
    /// it has no default.
    #[error("the question `{question}` has no answer")]
    #[exception(
        code = "E_NO_ANSWER",
        help = "Run the command in a terminal, send the answer to its standard input, or give the question a `.default()`."
    )]
    NoAnswer {
        /// The question, without colors.
        question: String,
    },

    /// The answer of a question was refused, and it could not be asked again.
    #[error("the answer to `{question}` was refused: {message}")]
    #[exception(
        code = "E_INVALID_ANSWER",
        help = "Give an answer that `validate()` accepts."
    )]
    InvalidAnswer {
        /// The question, without colors.
        question: String,
        /// Why, without the answer.
        message: String,
    },

    /// The user pressed Ctrl+C or Esc during a question. The program exits with 130.
    #[error("the question `{question}` was cancelled")]
    #[exception(
        code = "E_PROMPT_CANCELLED",
        help = "Run the command again to answer it."
    )]
    PromptCancelled {
        /// The question, without colors.
        question: String,
    },

    /// The terminal could not ask a question or read its answer.
    #[error("an error occurred while asking `{question}`")]
    #[exception(code = "E_INQUIRER_PROMPT", help = "{cause}")]
    InquirerPrompt {
        /// The question, without colors.
        question: String,
        /// What went wrong.
        cause: String,
    },
}
