//! What `self.logger` writes besides the levels: tables, boxes, columns, spinners and
//! tasks.

mod action;
mod boxed;
mod column;
pub(crate) mod figlet;
mod spinner;
pub(crate) mod table;
mod task;

pub use action::Action;
pub use boxed::{Instruction, Sticker};
pub use column::Column;
pub use spinner::{PromiseSpinner, Spinner};
pub use table::Table;
pub use task::{Task, TaskManager, TaskStatus};

pub(crate) use spinner::DOTS;
