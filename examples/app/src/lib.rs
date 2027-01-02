//! An application of Athenna, as a project writes it: its routes, a provider and its
//! commands. `src/main.rs` names nothing of it: `#[athenna::main]` keeps it in the program.

mod console;
mod providers;
mod routes;

pub use console::commands::{FailCommand, GreetingCommand};
pub use providers::AppProvider;
pub use routes::{console, http};
