//! An application of Athenna, as a project writes it: its routes, a provider and its
//! commands. `src/main.rs` names nothing of it: `#[athenna::main]` keeps it in the program.

mod commands;
mod provider;
mod routes;

pub use commands::{FailCommand, GreetingCommand};
pub use provider::AppProvider;
pub use routes::{console, http};
