//! What `#[command]` writes: plain data about a command, and the function that builds it.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use athenna_common::Result;
use linkme::distributed_slice;

/// How a field is read.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// One value.
    Single,
    /// One value that may be missing.
    Optional,
    /// Many values.
    Many,
    /// An option without a value.
    Flag,
}

/// An argument or an option of a command.
#[doc(hidden)]
#[derive(Debug)]
pub struct Field {
    /// The name, as `dry-run`.
    pub name: &'static str,
    /// The first paragraph of its `///`.
    pub description: &'static str,
    /// How it is read.
    pub shape: Shape,
    /// The letter of an option, as `r` for `-r`.
    pub short: Option<char>,
    /// The text of its default.
    pub default: Option<&'static str>,
    /// The values it accepts, for an enum.
    pub choices: fn() -> Vec<&'static str>,
    /// What is wrong with a text, without the text.
    pub check: fn(&str) -> Option<Problem>,
}

/// A command, as `#[command]` describes it.
#[doc(hidden)]
#[derive(Debug)]
pub struct Spec {
    /// The name, as `account:exempt`.
    pub name: &'static str,
    /// The first paragraph of the `///` of the struct.
    pub description: &'static str,
    /// The arguments, in order.
    pub arguments: &'static [Field],
    /// The options.
    pub options: &'static [Field],
    /// Run the providers before the command.
    pub load_app: bool,
    /// Keep the application running after the command, until Ctrl+C or SIGTERM.
    pub stay_alive: bool,
    /// The `APP_ENV` of the command, when nothing else set one.
    pub env: Option<&'static str>,
}

/// The future of a command that runs.
#[doc(hidden)]
pub type Running = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

/// A struct with `#[command]`.
#[doc(hidden)]
pub struct Registration {
    /// What the command takes.
    pub spec: &'static Spec,
    /// The path of the struct, such as `app::commands::Greet`.
    pub path: fn() -> &'static str,
    /// Build the command with the values that were typed, and run it.
    pub run: fn(Input) -> Running,
}

/// Every command, from every crate that is linked.
#[doc(hidden)]
#[distributed_slice]
pub static COMMANDS: [Registration];

/// The name of an argument or an option, for the messages.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub enum Name {
    /// An argument, as `name`.
    Argument(&'static str),
    /// An option, as `--name`.
    Option(&'static str),
}

impl Name {
    /// The name as a message shows it.
    pub(crate) fn describe(self) -> String {
        match self {
            Self::Argument(name) => format!("the argument `{name}`"),
            Self::Option(name) => format!("the option `--{name}`"),
        }
    }
}

/// What is wrong with a typed value. It never has the value.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// It is not one of these.
    Choice(Vec<&'static str>),
    /// It is not a whole number.
    WholeNumber,
    /// It is not a number.
    Number,
    /// It cannot be read.
    Invalid,
}

impl Problem {
    /// The message, for the field.
    pub(crate) fn message(&self, name: Name) -> String {
        let name = name.describe();

        match self {
            Self::Choice(choices) => {
                let choices: Vec<String> =
                    choices.iter().map(|choice| format!("`{choice}`")).collect();

                format!("{name} must be one of {}", choices.join(", "))
            }
            Self::WholeNumber => format!("{name} must be a whole number"),
            Self::Number => format!("{name} must be a number"),
            Self::Invalid => format!("{name} is not valid"),
        }
    }
}

/// The texts that were typed for a command, by field.
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct Input {
    /// The name of the command.
    pub(crate) command: &'static str,
    pub(crate) arguments: HashMap<&'static str, Vec<String>>,
    pub(crate) options: HashMap<&'static str, Vec<String>>,
}

impl Input {
    pub(crate) fn texts(&self, name: Name) -> Option<&Vec<String>> {
        match name {
            Name::Argument(name) => self.arguments.get(name),
            Name::Option(name) => self.options.get(name),
        }
    }
}
