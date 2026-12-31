//! Run the commands of an application.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). A command is a struct
//! with `#[command]`, whose fields are its arguments and options, and `impl Command`, which
//! does the work:
//!
//! ```rust standalone_crate
//! use athenna_artisan::prelude::*;
//! use athenna_common::prelude::*;
//!
//! /// Exempt an account from its subscription.
//! #[command("account:exempt")]
//! struct AccountExempt {
//!     /// The slug of the account.
//!     #[argument]
//!     slug: String,
//!
//!     /// Remove the exemption.
//!     #[opt(short = 'r')]
//!     revoke: bool,
//! }
//!
//! impl Command for AccountExempt {
//!     async fn handle(&mut self) -> Result<()> {
//!         let action = if self.revoke { "revoked" } else { "granted" };
//!
//!         self.logger.success(format!("Exemption {action} for {}", self.slug));
//!
//!         Ok(())
//!     }
//! }
//!
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() -> Result<()> {
//! Artisan::call("account:exempt acme --revoke").await?;
//! # Ok(())
//! # }
//! ```

extern crate self as athenna_artisan;

mod artisan;
mod boot;
mod child;
mod command;
mod error;
#[cfg(feature = "testing")]
mod fake;
mod handler;
mod help;
mod helpers;
mod key;
mod list;
mod output;
mod parser;
mod prompt;
mod read;
mod route;
mod spec;
mod split;
#[cfg(feature = "testing")]
mod testing;

pub use artisan::{Artisan, Call, Parse};
pub use athenna_artisan_macros::command;
pub use child::CallInChild;
pub use command::{Command, CommandLogger, Context};
pub use error::ArtisanError;
#[cfg(feature = "testing")]
pub use fake::LoggerFake;
pub use handler::{ConsoleExceptionHandler, ConsoleKernel, ExceptionHandler};
pub use helpers::{
    Action, Column, Instruction, PromiseSpinner, Spinner, Sticker, Table, Task, TaskManager,
    TaskStatus,
};
pub use key::KeyGenerateCommand;
pub use list::ListCommand;
pub use prompt::{
    CheckboxQuestion, Choice, CommandPrompt, ConfirmQuestion, EditorQuestion, InputQuestion,
    ListQuestion, SecretQuestion,
};
#[cfg(feature = "testing")]
pub use prompt::{FakeAnswer, PromptFake};
pub use route::{Route, RouteCommand, RouteValue};
#[cfg(feature = "testing")]
pub use testing::{TestCommand, TestOutput, TestRun};

/// Everything a project needs to use this crate, in one import.
///
/// `ExceptionHandler` stays out, because `http` has one of its own: write
/// `athenna_artisan::ExceptionHandler`.
pub mod prelude {
    pub use crate::{
        Artisan, ArtisanError, Choice, Command, ConsoleExceptionHandler, ConsoleKernel, command,
    };

    #[cfg(feature = "testing")]
    pub use crate::{TestCommand, TestOutput};
}

/// What the code of `#[command]` uses. It is not part of the API.
#[doc(hidden)]
pub mod __private {
    pub use crate::artisan::{run, wanted_env};
    pub use crate::boot::{Hooks, set_hooks};
    pub use crate::read::{
        Blank, ChoicesOf, Number, ReadEnum, ReadInto, ReadNumber, ReadText, Reader, blank,
        blank_or, flag, many, optional, problem, single, state,
    };
    pub use crate::spec::{
        COMMANDS, Field, Input, Name, Problem, Registration, Running, Shape, Spec,
    };
    pub use athenna_config as config;
    pub use linkme;
}
